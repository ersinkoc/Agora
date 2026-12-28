# 0113. Deep themes and community themes, and a theme is always data
Status: Accepted
Date: 2026-11-25

Accepted: 2026-11-25 (the maintainer, in the merger chat: "Accept and build"). The open questions were not answered; the proposed answers stand.

Extends ADR-0068 decision 5 (themes are data) and `docs/ux/themes.md` (format version 1). Answers ADR-0068's open question on
syncing themes per person. Touches ADR-0024 (simplicity and visual quality), ADR-0102 (colour rules in `visual-language.md`) and
the hub's page policy (`crates/agora-hub/src/web.rs`).

## Context

The maintainer wants the window to be restyled much further than it can be today, as far as the most customizable agent workspaces go: deep visual customization, themes
made and shared by a community, and plugins (ADR-0114).

**What exists.** Theme format 1 is built in the web window (`themes.md`). A theme is a JSON file of about 25 tokens: surfaces, text,
accent, the five state colours, two font lists, the base text size, the spacing unit and four corner radii. Every value is checked
(colours `#rrggbb`, sizes in ranges, font lists from a safe alphabet), the readability pairs must pass WCAG AA or the theme is not
applied, and tokens are set one by one with `style.setProperty`, so a value can never become CSS of its own. Themes are imported
and exported as files and kept in the browser. The terminal palette follows the scheme, the terminal client has no themes
(ADR-0068 rung 5), and nothing is shared through the hub.

**What others do** (research of 2026-11-25, sources in the PR):
- **In the most customizable agent workspaces, flexibility comes from chrome and layout, not from more colours.** One such
  terminal app has 19 colour tokens with light and
  dark variants. Its desktop app has a pure-data theme (`background`, `foreground`, `selection`, `cursor`, 16 ANSI colours,
  optional panel overrides). What looks different between its gallery entries is borders, gaps, padding, bar positions, status
  segments and per-block backgrounds, set in layouts.
- **Zed, Helix and Zellij themes are pure data against a schema.**
- **Every theme incident found was code labelled as a theme, not bad theme data:**
  - the 2025–2026 VS Code "GlassWorm" colour themes declared JavaScript entry points;
  - a Neovim colorscheme is a script;
  - in one agent workspace, a layout can load a code extension.
- **CSS is not inert.** Attribute selectors with `url()` read page data out character by character, and Mermaid CVE-2022-31108
  turned a theme variable into CSS injection. CSS can also hide or restyle a warning.

## Decision

1. **A theme stays data.**
   - A theme, or a theme pack (decision 5), never contains or references code.
   - It never contains raw CSS, `url()`, remote fonts or images from the network.
   - Every value is one of a closed set of kinds (colour, size in a range, a value from a list, a font list of installed fonts)
     and is applied per token as today.
   - A file with an unknown field or kind is refused whole, with every problem listed (as in format 1).
2. **Format 2 goes deeper where the look actually comes from.** `"agora-theme": 2`; format 1 files are still read.
   - **Both schemes in one file:** `light` and `dark` sections, and `inherits` (a built-in theme's id) so a theme can be a few
     lines.
   - **Terminal palette:** the 16 ANSI colours, background, foreground, cursor and selection, used by every terminal pane.
   - **Regions:** surface, text and line colours per region:
     - sidebar
     - tab bar
     - pane bar
     - status line
     - cards
     - inputs
     - buttons
     - the conversation's agent and person entries
     - code blocks
     - syntax colours (today derived; a theme may set them, and they still default to the derived ones)
   - **Chrome, as values from lists, never CSS:**
     - pane borders (auto, always, off)
     - pane gaps (0–16 px)
     - line width (0–2 px)
     - tab bar at the top or bottom, and tab style (underline, filled, pill)
     - density (compact, normal, roomy)
     - how a state is shown (dot, symbol, word: always with its word in the tooltip and to screen readers)
     - one of the built-in icon sets
     - shadow strength (none, soft, strong)
     - motion (follow the system, reduced, off)
   - **Text:** the UI and mono font lists (installed fonts only), weight, line height, and ligatures on or off.
3. **What no theme can change (the floor).** A theme can make the window look like anything, but it can never make the window
   lie or hide what needs the person:
   - **Not themeable:**
     - the danger red and the removed-line colour (`--danger`, `--diff-removed`);
     - the "needs you" treatment (shape, word and position, not only colour);
     - the frame and text of an approval card, including the action it asks about;
     - the focus ring;
     - the plugin marker (ADR-0114).
   - **Floors that hold under any theme:** text no smaller than 12 px and hit targets no smaller than the platform minimum.
   - **The readability check covers every new pair:** each region's text on its surface, the terminal's foreground on its
     background, and states on every surface. A failing theme is shown with its problems and not applied (as today).
     ANSI colours other than the foreground are only warned about, since programs choose them.
4. **Every client reads the same file.**
   - **Web and desktop window:** CSS variables, as today.
   - **Phone layout:** the same tokens.
   - **Terminal client:** maps colours to what the terminal supports (truecolor, 256 or 16) and the chrome values it can draw
     (borders, gaps, density). It ignores the rest, visibly, in its theme list.
5. **Theme packs: a theme with its layout and keys.**
   - A pack is one JSON file bundling one or more themes, saved layouts (`layout.md`) and, once ADR-0068 rung 4 exists,
     keybindings.
   - A layout in a pack names panels only by id. A panel the window does not have (a plugin's panel, ADR-0114, or a newer
     client's) shows the existing "unknown panel" placeholder. A pack never installs or enables anything.
6. **Sharing.**
   - **Files, as today:** import, paste, drag-drop and export, plus "Export as pack".
   - **Per person through the hub:** the person's themes, packs and choice, so the phone and the laptop agree.
     - The hub keeps them as an opaque, size-capped (256 KiB per person) settings value and never reads them; every client
       validates on load.
     - This needs a schema message, added append-only.
   - **A community catalog,** off until the owner turns it on:
     - **Where themes live:** a public repository of theme and pack files under the project.
     - **Review:** every addition is reviewed, and its CI checks the schema, the readability floor and that there are no
       extra fields.
     - **Fetching:** the **hub** fetches the index and the files on the owner's command (`agora hub themes update`, like
       `agora hub prices update`). The window never loads anything from another origin, and its page policy is unchanged.
     - **Installing** copies the data. An installed theme changes only when the person picks a newer version.
7. **The editor grows with the format.** It gets every new token and chrome value, a live preview of each region (terminal
   included), the floor shown as locked rows with the reason, and "Export as pack". The panel stays `theme` (layout.md).

## Alternatives considered

- **Raw CSS themes** (Obsidian): the most freedom, and the reason people like it. Rejected: CSS can read page data out and can
  hide or fake an approval or warning. Obsidian needs a page policy and still cannot stop restyling.
- **Themes as code** (Neovim colorschemes) or **themes shipped as extensions** (VS Code): rejected; the theme incidents found were
  all of this kind.
- **Only more colour tokens:** cheap, but it misses what makes the most customizable workspaces look different (chrome and layout).
- **The browser fetches the catalog:** rejected; it needs the page policy opened to another origin, and the hub already fetches
  outside data for prices.

## Build order

1. Format 2 in the web window: both schemes, terminal palette, regions, chrome values, the floor and its checks, editor rows.
2. Packs (themes, layouts and keybindings). Done: `docs/ux/themes.md`, "Theme packs": the pack format, Import pack… with a preview
   and Export as pack… in the theme editor, and the terminal client reading a pack's themes from its themes folder.
3. The terminal client reads format 2 (ADR-0068 rung 5). Done: `docs/ux/themes.md`, "The terminal client".
4. Per-person sync through the hub (schema message, fixtures). Done: `docs/ux/themes.md`, "Keeping themes the same on your devices":
   `UserSettingsGet` and `UserSettingsSet` (the hub keeps each person's value opaque, at most 256 KiB, versioned; hub schema 17), the
   window's merge by lasting id with removal marks, packs kept as files and offered through the Import pack preview, and "Keep my themes
   the same on my devices" in Settings > This device.
5. The catalog repository and `agora hub themes update`. Hub side done: `agora hub themes on|off|status|update`, `ThemeCatalogList` and
   `ThemeCatalogGet`, and the Catalog section of the theme editor (`docs/ux/themes.md`, "The community catalog", which also gives the
   repository layout the hub expects). The catalog repository itself is the maintainer's to create.

## Verification

- **Refused:** a theme with any of `url(`, `@import`, `;`, `}`, `expression(`, `<` in any value, or with an unknown field, is
  refused, and no `style` property is set.
- **The floor:** a theme that sets the danger colour, the approval card's colours or the focus ring is refused with the reason.
  A theme that passes leaves the approval card pixel-identical in a screenshot test.
- **Readability:** fails for each new pair below AA; ANSI colours only warn.
- **Round trips:** format 1 files open unchanged. A format 2 file exported and imported is identical.
- **Terminal client:** a truecolor theme on a 16-colour terminal maps every colour to a readable one.
- **Sync:** a settings value over 256 KiB is refused by the hub. A value a client cannot read leaves the built-in theme in use
  and shows why.
- **Screenshots** in both default themes and one community theme (ADR-0024).

## Open questions

- **Background images from a local file**, stored with the theme as data and size-capped. Proposed: not in format 2.
- **Who may install from the catalog:** every person for themselves, or only the owner? Proposed: every person, once the owner
  has turned the catalog on.
- **Where the catalog lives:** the project's own repository, or a separate one? Proposed: separate.

## Amendment: a frame colour per machine (decided 2026-11-30)

Decided by the maintainer's "evet" of 2026-11-30 (recorded in bc7de367; roadmap M5.3): a frame colour per machine (and later per
project), so a person does not type into the wrong machine. Built as follows (t-326):

- **The colours are tokens, not a theme's own.** The agent palette's teal, violet, sky and mint, which every theme already sets
  readably. Amber stays "needs you" and rose is the danger red (ADR-0102); slate is left out, because it is too close to a plain
  border to tell a machine by.
- **Every window agrees with no setting.** Each machine has a hash colour: FNV-1a (32 bit) over its id, modulo the palette. Among
  the machines a window knows (those it lists and those its agents run on), the colours chosen on the device come first; then the
  others, in id order, take their hash colour or the next free one. So four machines get four colours. Shared vectors:
  `schema/fixtures/machine-colour/vectors.json`, which the web window and the terminal client check. The cost of that: a colour that
  is not chosen can change when a machine is added or forgotten, since one sorted before it may now hold its colour. Choosing a
  colour (its own one too) keeps it. Storing the shown colour the first time a device sees a machine would stop the shift, but then
  two devices could show the same machine in two colours, which is what "every window agrees" rules out.
- **A choice is per device for now.** It lives in the browser's own storage (`agora.machineColours.v1`,
  `{ v: 1, machines: { <id>: <colour> } }`), like the layout. Syncing it across a person's devices would be a third UserSettings key,
  a schema change with its own decision; it waits on the maintainer.
- **Where it shows.** With two machines or more, an agent's pane bar carries a 2 px line of its machine's colour along its lower edge
  (the focus and "needs you" ring keeps the upper edge), and each machine card has a **Frame colour** row of swatches. With one
  machine nothing is shown.
  *Note of 2026-12-28 (accepted with the shape's pictures, t-15766):* the 2 px line along the bar's lower edge is now a small mark in the
  same colour before the machine's name in the pane's head, or after the agent's avatar where the pane is too small to show that name.
  What it means, when it is shown and how it is chosen are unchanged.
- **Build status.** The web window is built (docs/ux/main-window.md). The terminal client shows each machine's default colour
  (`crates/agora-tui/src/machine_colour.rs`, the same vectors): with two machines or more, the tab in front is followed by a block
  in its machine's colour (in place of the space, so the tabs keep their columns), and under a theme with pane borders the rule
  under the tabs takes that colour. It keeps no choice of its own yet: a colour chosen in a browser stays in that browser.

### Per project (t-571, 2026-12-01)

The same decision's "and project", decided like the machines and tried in screenshots first (variants on a study branch, chosen
with agent-113):

- **One meaning per mark.** The line on the pane bar stays the machine's, the safety mark against typing into the wrong machine.
  A project's colour is on its **folder icon**, wherever the project is named: the Agents list's folder rows (by machine), its
  Project headings (by project) and an agent's header (machine › project › branch). Two stacked lines read as one busy stripe, and a
  line that showed the project would change what the line means (a violet one is also hard to tell from the accent).
- **The same rules as a machine's.** The same palette and hash, collision free over the projects the window knows (those its agents
  work in, by the hub's project id, which is the same on every machine: every checkout and worktree of a project share its colour);
  ids are ordered by code point (UTF-8 byte order), since a project id may hold any character. Shown only with two projects or more;
  an agent outside any project takes none. Shared vectors: `schema/fixtures/project-colour/vectors.json`.
- **Changed in one place** (ADR-0024): the colour menu on a Project heading. Per device (`agora.projectColours.v1`,
  `{ v: 1, projects: { <id>: <colour> } }`); every choice is kept, the project's own colour too. A synced value waits with the
  machines' on the same schema decision.
- **The terminal client** draws a project heading's name in its project's default colour (the same vectors; it keeps no choice).
- **A known limit.** The four colours are also the agent avatars' (an agent named "claude · teal"), and a machine and a project
  can share one; each mark says which it is by its shape (a line, a folder, an avatar), never by the colour alone.
- **Proposed, 2026-12-13: project colour on the project-first head card.** Only the project-first view adds a soft background
  (`--tint`) and a hairline in the project's colour. Keep the plain background if the tint would take text below 4.5:1 contrast
  or an indicator below 3:1. This helps people distinguish projects in narrow panes where the name may be cut short.
  The machine keeps its line. The four colours repeat, so the name still identifies the project.

2026-12-01 (the maintainer's "evet hepsine evet" of 2026-12-01, to agent-113's recommendation list): a frame colour chosen on one device is synced to the person's other devices as a third UserSettings key,
later (schema and a short ADR when it is built).

## Amendment: a second icon set, and a closed list gains a value (Accepted 2026-12-13, t-6699)

Status: Accepted 2026-12-13 (the maintainer: "hepsi önerdiğin gibi, 39 ve 47 hariç", [seventh round, item 38](../backlog/decisions.md#decided-waiting-on-the-build), option (a)).
Built 2026-12-16 (t-6699, agent-249; agent-226's drafted export no longer existed, so it was rebuilt from this text).

Roadmap M5.8 ("more than one icon set") and decision 2 above ("chrome includes one of the built-in icon sets"): today `chrome.icons` has
one word, `lines`. This amendment adds a second, **`rounded`**.

- **What it is.** Tabler's outline icons (MIT, Copyright (c) 2020-2026 Paweł Kuna, `@tabler/icons` 3.58.0), one glyph for each of the 68
  names the window draws, on the same 24-unit grid with the same 2-unit round stroke as Lucide's, so `Icon` draws both the same way. The
  systems a machine runs (Windows, macOS, Linux) keep their own marks in both sets. Vendored as plain path data by
  `scripts/vendor-icons.mjs` (the source version is named in the script and in the generated file's first line, so a re-run gives the same
  file), with the notice in `THIRD_PARTY.md`.
- **Its own chunk.** The set is a chunk of its own (about 2.9 kB gzip), fetched the first time a theme names it. The first set stays in the
  window's own chunk, so the window's gzip budget does not move (the build's size check passes: the window 96.2 %). While the chunk loads,
  and for a name the set has no glyph for, the window draws `lines`: never a blank.
- **`lines` stays the default** for the format, the built-in themes, every starter theme and an absent key. No shipped theme names
  `rounded`: a person has it only by choosing it in the editor's Icons row (or by importing a theme that names it).
- **The terminal client** draws no icons. Its theme reader accepts the word (so it does not refuse such a theme) and ignores it.
- **The hub** holds a person's themes as opaque values (`agora.themes.sync.v1`) and checks none of it, so nothing changes there.

**Compatibility with older clients.** This is the first value added to a closed list after format 2
shipped, and the format number stays 2 (the file's shape does not change; a list's values are the reader's). A reader older than this
change (a window, or a terminal client, from before it) does not know the word, and reads a theme that names it as it reads any bad
value (`docs/ux/themes.md`, "A theme with any problem ... is refused as a whole"): the theme is not applied, **nothing is guessed, and
nothing is lost**. For the themes synced between a person's devices the existing rule already covers it: "something the window cannot
read is not applied ... until then it is written back as it was, so a theme from a newer window survives an older one", and the editor of
the older window names it under *Your packs and devices* with its problem. So an older window does **not** fall back to `lines`: that
code is already shipped and cannot be changed. Who meets this: only a person who picked `rounded`, on a device that is behind.

**A warning in the editor, if cheap.** The editor cannot know what another device runs, so the warning is a fixed line in the Icons
row's hint: "Rounded is newer: a window or terminal client older than this one does not read a theme that uses it." (en and tr words in
`web.ftl`). One locale key per language; no new logic. It is in the drafted code.

**Separate, later: a fallback for future words.** A reader could treat an unknown word in this one field as `lines` plus a warning, so a
theme that names a future set would still apply on an older window. That changes the format-2 rule that a bad list value refuses the whole
theme, for one field, and it only helps readers written after it ships. It is **not** part of this amendment and not decided here: it
would need its own decision (and a note in `docs/ux/themes.md` on which fields may do so), and the same rule for the terminal client.

**What the build is** (built 2026-12-16): `look.ts`'s list gains `rounded`; `iconSetRounded.ts` (generated) and
`iconSets.ts` (the chosen set, loaded on demand, a word no set has keeps `lines`); `Icon.tsx` draws from the chosen set; `applyTheme`
tells it the word; the editor's Icons row shows "Rounded" (en and tr); the terminal client's list takes the word; `docs/ux/themes.md`
(the chrome table, "Not yet" list), `THIRD_PARTY.md`, a changelog fragment. Tests: every name has a glyph in the new set, the word is
after `lines` in the list, the set is drawn after it loads and `lines` again after a change back (also when the person changes theme
before the chunk arrives, and for a word no set has), and the format-2 round trip. Screenshots of Lines and Rounded in both themes were
read; the Docker visual run for `lines` is the gate for "pixel-identical".

**Built (t-6699, 2026-12-16).** `components/iconSetRounded.ts` is generated by `scripts/vendor-icons.mjs` from Tabler 3.58.0 (71 names, the same as
Lucide's; `restore`, `flow` and `stopCircle` use Tabler's `arrows-minimize`, `schema` and `player-stop`, the nearest readable marks), a chunk of
about 3.0 kB gzip (12.5 kB raw); the window's own chunk grew by 0.8 kB gzip (the loader, `iconSets.ts`, and the hook in `Icon`), so the window
passes at 95.1 % of its budget and the whole dist grew 3.2 kB. The Docker visual run shows `lines` unchanged. A contact sheet of every name in both
sets was read before the final map. The terminal client's list takes the word (`crates/agora-tui/src/theme/mod.rs`).

## Amendment: frame colours are kept the same on a person's devices (Accepted 2026-12-17, t-6652)

Status: Accepted 2026-12-17 (the maintainer, 2026-12-17, relayed by the leader, in the message "tamam, hepsi önerdiğin gibi:":
"6. Şema: t-6652, t-6768, t-6758 evet."). Builds on the 2026-12-01 line above ("a third UserSettings key, later") and the 2026-12-11 decision "yes, when a
person asks" (decisions.md, third round, item 14). The maintainer gave the schema OK on 2026-12-17; as it turns out, nothing in
`schema/` changes (point 1).

1. **A third key, `frame_colours`.** The hub's closed key set (`KEYS` in `crates/agora-hub/src/user_settings.rs`) gains one word. The
   `key` of `UserSettingsGet` and `UserSettingsSet` is already a plain string, so **no message changes shape and no proto number is
   used**: only hub code (the constant and its tests) grows, plus the key's name in the comment of `schema/agora/v1/settings.proto`
   and in `docs/specs/protocol.md`, if they list the keys (as ADR-0140 did). Everything decision 6 says of a value holds: per person,
   opaque to the hub, at most 256 KiB, versioned (`settings.stale`), tagged, under the 60-writes-a-minute budget shared by all keys.
2. **The value** is the window's own, JSON, format 1, written in one order (sorted by id) so a value read and written back unchanged
   is not written:
   `{ "agora-frame-colours": 1, "machines": { "<machine id>": { "colour": "teal", "at": <ms> } }, "projects": { "<project id>": { "colour": "violet", "at": <ms> } } }`.
   A colour is one of the four frame colours (`teal`, `violet`, `sky`, `mint`), checked again by every window that reads it. An
   **empty `colour` is a removal mark**: the person went back to the default colour at `at`, so that reaches the other devices instead
   of the old colour coming back. (One entry with a time per id replaces the separate `removed` list the themes use, as for agent
   names in ADR-0140; the two stay in step by construction.) At most 500 entries across both maps, marks included; the oldest go
   first. An id is at most 200 bytes; an entry that is not readable is kept as it was and not applied.
3. **Merging** is by id inside each map: the entry with the later `at` wins, the hub's on a tie (so two devices never write their own
   over each other's). A time is believed only up to the hub's now (from `Welcome`) plus 5 minutes, as for themes. A value of a newer
   format is neither read nor written over; unknown top-level fields are written back as they were. A value with another person's tag
   replaces what the browser holds and nothing of the browser's is merged into it (decision 6's tag rule).
4. **The local stores stay the fallback.** `agora.machineColours.v1` and `agora.projectColours.v1` keep their shape and remain what the
   window draws from; the synced value is merged into them when read, and a choice made here is written to them first and to the hub
   1.5 seconds after the last change. The local stores gain a time per choice kept beside them (`agora.frameColours.at.v1`), so a
   choice made before this version counts as made at time 1 and a new device takes an existing one's colours.
5. **The switch is the themes one.** "Keep my themes the same on my devices" (`agora.themes.sync.v1`) also governs this key: on, a
   colour chosen for a machine or a project shows on the other devices when they come back into view; off, nothing is read or written
   and nothing changes from today. No new setting and no new word in Settings; the screen's text says "themes", so the **words** of
   that switch are the one open question: either they stay as they are (a colour is part of how the window looks) or they widen to
   "Keep my look the same on my devices". The first costs nothing; the second changes en/tr strings and screenshots. Decided: stay
   for now; the mismatch is a follow-up (`docs/backlog/follow-ups.md`), and the hint under the switch may name colours (step 4, if
   cheap in en and tr).
6. **A value the window cannot read** (a colour that is not one of the four, an id that is too long, a newer format) is not applied:
   the local choice stays on screen and the entry is written back as it was (a newer format is not written over at all). Unlike a theme,
   it is **not listed in Settings**: a colour that cannot be read costs a person nothing to see (they choose again), so the note this
   point first asked for was left out when it was built. Safe mode and a hub that does not know the key (`protocol.invalid_message`,
   `field: key`) keep colours per device, as today, and say nothing.
7. **Scope.** Only the person's own windows read the value. The terminal client keeps its default colours: showing a chosen colour
   there would need `agora tui` to read `UserSettingsGet`, which is not part of this decision.

**Build steps** (each under 1 hour, reviewed before it is pushed): (1) this amendment; (2) hub: the key in `KEYS`, tests for a write
under it, over the cap refused, an unknown key still refused, a stale write, and another person's value not readable; a fixture
adding a write under the key; (3) window: `apps/web/src/net/frameColoursSync.ts` beside `agentNamesSync.ts`, with Vitests for the
merge, a removal mark, an unreadable value, the tag rule and sync off; (4) `docs/ux/themes.md` (the sync section), this ADR's build
line, a changelog fragment, check-docs, and a visual run only if a screen changes (none is planned).

**Built.** Step 2 (hub): 3c27d05e8, with the audit words in abd616e5a. Step 3 and 4 (window): `apps/web/src/net/frameColoursSync.ts`
and `frameColourAt.ts`, the hint under the switch naming colours in en and tr, `docs/ux/themes.md` ("Frame colours follow the same
switch"). The follow-up in `follow-ups.md` about the switch's wording is removed: the hint names colours, the label stays.

## Amendment: a machine, a project, a kind and a state may have any colour (Accepted 2026-12-26, t-15592)

Status: Accepted. The maintainer asked for it on 2026-12-26: beside the four frame colours, a person may choose any colour for a
machine, a project, a kind of agent or a state's head. "One of the four" (the amendment above, points 2 and 6) stays the rule for the
**automatic** colours only, which do not change; amber, red and grey, never automatic, may be chosen. No schema change: the hub keeps the value
opaque.

1. **A colour is one of the four names or `#rrggbb`** in lower case, read by one strict reader (`apps/web/src/themes/custom.ts`)
   wherever it is stored or comes in. Anything else is left out, since what passes goes into CSS.
2. **The synced value keeps custom colours in a field of its own**, format 1 as before:
   `"custom": { "machines": { "<id>": { "colour": "#1f8fff", "at": <ms> } }, "projects": { … } }`. In the old maps the same id has the
   nearest of the four names (by hue) with the same time. A window from before cannot read `#rrggbb`; written in the old maps, such an
   entry would be replaced by that window's own older choice. As it is, that window shows the near name and writes `custom` back as it was
   (point 3 above). A new window takes the later of an id's two entries, the custom one on a tie, so a name chosen or a choice
   taken back later in an old window still wins. A removal mark is written in both places.
3. **It is always readable.** The chosen colour is stored, and shown in its swatch, as it is. A head filled with it has black or white
   words, whichever has more contrast (one always has 4.5:1), at rest and under the pointer. As a line, a dot or an icon it moves towards the
   theme's text only as far as 3:1 needs, as a name's colour as far as 4.5:1 needs, and as a tint it is as strong as the words and the
   states' marks on it allow. This is worked out once for each colour and again when the theme changes.
4. **A state's colour is its head's**, in the Agents list by state. The state's mark keeps its own colour everywhere, so amber still
   means "needs you".
5. **Scope.** Colours of kinds and states stay on the device, under the group titles' own key. The terminal client draws automatic
   colours only, as before.

## Amendment: a theme may suggest a card look, which a person follows by choice (Accepted 2026-12-20, t-11470 step 5)

Status: Accepted in substance. The maintainer, 2026-12-20, relayed by agent-224, answering (a), (b) or (c) on
`docs/ux/agent-cards.md` section 6: "önerilerine evet" (yes to the recommendations), that is (b). Designed by agent-272; the build waits
for the queue ahead of it, and agent-249 reads the theme-format part. No schema change: a theme is the window's data, and the hub keeps it
opaque (decision 6).

**Why.** Decision 2 lets a theme colour cards (the `cards` region) but not shape them: frame, fill, rail, logo, density and spacing are
the person's card design (`apps/web/src/components/cardLayouts.ts`). A theme author who wants cards to match a theme cannot say so, and
a person who likes a theme rebuilds its look by hand. The card's content stays the person's.

1. **The format.** Theme format 2 gains an optional top-level `card` object, the same in both schemes (a shape, not a colour). Every
   value is one word from the card designs' own closed lists, never CSS and never a field:
   - `frame`: `plain`, `stripe`, `panel`, `ledger`, `ticket`, `aura`, `ring`;
   - `fill`: `base`, `raised`, `tinted`, `status`, `agent-colour`;
   - `rail`: `off`, `number`, `role`, `kind`, `state`;
   - `logo`: `none`, `small`, `large`, `end`;
   - `density`: `comfortable`, `compact`, `rich`;
   - `spacing`: `normal`, `tight`, `roomy`.

   Each key is optional; a key left out keeps the default design's value. `inherits` takes the parent's block as for every other
   value. An unknown key or word refuses the theme whole, every problem listed (decision 1). A list that grows later gains its word
   the way the icon sets did (Amendment of 2026-12-13): an older window reads a newer word as a bad value and does not apply the theme.
2. **No lines.** A theme never says which fields a card shows (`lines`, `featured`): a card's content is the person's, so a theme can
   never hide a card's state, machine or project.
3. **The person decides.** Agent card designs gains one choice for all cards, "Follow the theme" (a reserved design id beside the
   built-in and custom ones). It is not the default: every person keeps the design they have, and nothing on screen changes until they
   pick it. When picked, cards use the default design's lines with the theme's `card` values; a theme with no block draws the default
   design. A design set per agent, project, machine or state still wins over it (the order `targets`, `byState`, then the one for all).
   The editor's preview shows the theme's look when "Follow the theme" is chosen.
4. **The floor holds.** Decision 3 is unchanged: the state mark and its word, the Needs you treatment, the approval card and the focus
   ring cannot be reached. The colour rule of `docs/ux/agent-cards.md` section 2 holds under any theme: an amber or rose agent's colour
   never reaches a frame or fill (`agent-colour` falls back to the base fill for them). The theme's `motion` governs the working ring's
   breathing and the card's turn to its back; `prefers-reduced-motion` still wins.
5. **Every client.** The terminal client ignores the block, visibly, in its theme list (decision 4); its cards are its own.
6. **Packs, sync and the catalog.** The block travels inside the theme: a pack, "Keep my themes the same on my devices" and the
   community catalog's CI check (schema, no extra fields) carry it with no change of their own. A person's choice of "Follow the
   theme" is part of their card preferences, which already sync where card designs do.

**Build steps** (each pushed alone, with its gates): (1) the format: `card` in `themes/look.ts`'s validation beside the chrome lists,
`inherits`, a golden test that a theme can never reach `lines` or `featured`, docs/ux/themes.md's format table; (2) the window: "Follow
the theme" in `CardThemes.tsx` and `cardLayouts.ts` (the reserved id, its order under `targets` and `byState`), en/tr words, Vitests
for the precedence and the colour rule's fallback; (3) one starter theme with a block, the Docker visual of it in both schemes at 1440 and
390, e2e of the choice and `reachable.json` rows, a changelog fragment. Window budget: about 1 KB gzip.

**Built.** Step 1, the format: `look.ts` `CARD` (the lists `cardLayouts.ts` now reads), read and written by `themes/file.ts`, kept by a
copy, the store and sync; the terminal client reads the block alike (`theme/file.rs`) and lists "the agent cards' look" as not used.
Step 2, the window: "Follow the theme" is the reserved design id `theme` (`cardLayouts.ts` `THEME_DESIGN`), kept only as the one for all
cards: a state, target or pin naming it is dropped when read, and a pin of it is refused when saved. Two points the text above left open,
settled in the build:
- *The default design's lines.* The default design is Classic, a row with no lines, so a followed theme's cards show Classic's facts as
  lines, `name · number · role` and `model · effort · context` (`themeLines`; a design line holds three facts, and two lines keep the
  row's height), in the block's frame, fill, rail, logo, density and spacing; a word the block leaves out is its list's default. What
  else the row shows stays the row's and the designs': a helper's "started by" note (`parent`), the agent's use (`cpu`, `ram`), its
  avatar (a card's picture is the block's `logo`) and its kind in place of an unknown model. Requests, limits and state show on every
  card, as on every design. A theme with no block, an empty one, or (somehow) a word off a list draws
  Classic's row.
- *The order.* A design set for the card's state comes first, then one set for its agent, project or machine, then the one for all cards,
  which may be the theme's; that is the order the window always had and its editor's hints name, so "the order `targets`, `byState`" in
  decision 3 reads as the list of what wins over the theme, not their order between them.

A window from before step 2 reads the selection `theme` as unknown and draws Classic; if it saves card designs it writes Classic back,
so a person with an older window open beside a new one can lose the choice (and picks it again).

Step 3, a theme to follow: no starter of the project's own has both schemes (Classic, which has, holds the window from before
Nightfall), so two do, one in each: Aurora (dark) `{ frame: aura, fill: tinted, logo: small }` and Lagoon (light) `{ fill:
agent-colour, logo: small }`. The small logo keeps the avatar Classic's row has; Lagoon parts its cards by colour alone, no outline
(ADR-0024 Amendment D decision 3). The third-party palettes stay colours only. The Docker visual's `cards-theme` page chooses both,
one per scheme, at the runner's desktop width (1280; the phone's Agents list has no address in the built demo); `e2e-card-editor`
follows them, from the first frame and across a reload, with an agent's design first, and in the phone's list at 390 px. The terminal
client lists the two blocks as not used. A copy or export of either now carries its `card` block, so a window or terminal client from before step 1
refuses that file as having an unknown key, as decision 1 says for any newer word.

## Amendment: Nightfall's ground, brand and canvas are theme values (Accepted 2026-12-20, t-12053)

Status: Accepted with [ADR-0024 Amendment D](0024-simplicity-and-visual-quality.md#amendment-d-2026-12-20-t-12053-nightfall-a-modern-window-told-apart-by-colour-instead-of-lines)
(the maintainer, 2026-12-20, about 22:15, relayed by agent-224: "evet" to both as pushed in e598853e5). He said "evet" to the Nightfall direction on 2026-12-20 (about 21:55), and told us not to forget the theme system and
not to change only colours. Drafted by agent-272. No schema change: a theme is the window's data, and the hub keeps it opaque.

**Why.** Nightfall is the built-in look, so it is built through themes and not beside them. Every theme, built-in, starter, a person's own
or from the catalog, must draw Nightfall's shape in its own colours. The Classic starter theme must be able to draw today's flat window.

1. **Six derived colours, never set in a file.** Like `text-12` (`DERIVED` in `themes/tokens.ts`), they follow from tokens a theme already
   has. A file that names one is refused with the existing "follows from" problem. So no theme file changes, and an older window reads every
   theme it read before:
   - `ground`, the window's frame behind the canvas: `surface-0` mixed 45 % toward black in a dark scheme, or 5 % toward `text` in a light
     one;
   - `brand-from` and `brand-to`, the gradient's ends: the accent in OKLCH at lightness 0.555, its hue turned −17° and +13°, and its own
     chroma ×1.2 and ×1.3, at most 0.22 and 0.24 (out of sRGB, the chroma shrinks 5 % a step until it fits);
   - `inset`, under code, diffs and the terminal: `ground` and `surface-0`, half and half, in a dark scheme; `surface-2` 3 % toward
     `text` in a light one;
   - `side`, the side column: `surface-0` taken halfway to `surface-1` in a dark scheme, or halfway to `ground` in a light one;
   - `on-brand`, the ink on the gradient: white. If white is under 4.5:1 on either end, both ends are darkened in steps of 0.02 lightness
     until it passes. This always ends, since white passes on black.

   Mixes are in sRGB as written, rounded half up to whole bytes; `themes/derived.ts` is the reference, held to
   `themes/derived.vectors.json`. With `layout: flat`, and always in High contrast, they are today's window: `ground` and `side` are
   `surface-0`, `inset` is `surface-2`, and the brand is the accent itself with `on-accent` on it.

   A later amendment may make them settable. Until then a theme author shapes them through `surface-0`, `text` and the accent. The
   contrast checks gain `text` and `text-muted` on `ground`, `inset` and `side`, and `on-brand` on both ends, at 4.5:1. These are
   **warnings**, not refusals: a stored theme that is refused is dropped (#1021).

   *Corrected 2026-12-20 in N1a-1*, by agent-272 with the leader's explicit GO (agent-224, 2026-12-20, about 22:35: "GO on the three
   corrections … They serve what he approved (Classic keeps today's look, no loud reds, contrast holds); record them in the amendment
   text … no need to put them in front of him"). The text the maintainer accepted said: the brand at a fixed chroma 0.22 and 0.24;
   `inset` as `ground` and `surface-0` half and half in both schemes; and nothing about the brand under a flat layout. Now: the chroma
   follows the accent's, since a fixed 0.22 made sand's terracotta a loud red beside the danger red and graphite's grey an olive;
   Light's `inset` steps from `surface-2`, since the midpoint equalled `side`; and the flat layout keeps the accent, so Classic keeps
   today's look and High contrast keeps black on yellow. Every built-in and starter theme passes every new pair.
2. **Two new chrome words, written only when not at their default:**
   - `layout`: `canvas` (the work on a raised canvas inset on the ground, Nightfall) or `flat` (today's window: one surface to the
     edges). Absent means `canvas`.
   - `glow`: `soft` (a wash of the brand's two hues at the canvas's top) or `none`. Absent means `soft`.

   Neither is CSS. High contrast always draws `flat` and no glow, whatever it is given. Today the writer writes every chrome word. From
   this change it **leaves out a word added after format 2's release while it holds its default**, so a theme copied from a built-in or
   made in the editor names neither. Only a theme that turns one off (Classic, or a person's choice) names it.
3. **Older readers.** As with `rounded` (Amendment of 2026-12-13), a window or terminal client from before this change refuses a theme
   that names `layout` or `glow` as a whole: nothing is guessed, and a synced theme is written back as it was. By rule 2 only a theme that
   turned one off meets this, on a device that is behind.
4. **The radii** stay the tokens they are (`radius-xs` to `radius-l`), with Nightfall's values in the built-ins. The rule "no dividers
   where space does the job" belongs to the kit's and the shell's own CSS, not to a theme value. No theme can bring ruled lists back,
   except that High contrast keeps its borders.
5. **Built-ins and the Classic starter.**
   - Dark and Light take ADR-0024 Amendment D's values.
   - **Classic**, a new starter theme in both schemes, holds today's values with `layout: flat` and `glow: none`. It is read-only like the
     other starters and can be copied.
6. **The terminal client** reads the two words, so it never refuses such a theme, and lists them as not used (decision 4). It derives
   `ground` alike for its outer background. Its palette test follows the built-ins' new values.

**Build.** This is part of ADR-0024 Amendment D's slice N1:
- `themes/tokens.ts` (`DERIVED` and the derivations) and `tokens.css`;
- `look.ts`'s `CHROME`;
- `file.ts`'s writer rule, with golden tests: an old file reads the same, a default word is not written, and a derived token in a file is
  refused;
- the editor's contrast pairs, the starter and en/tr words;
- `theme/file.rs` and its test;
- `docs/ux/themes.md`'s format table.

*Built 2026-12-20* in two steps: N1a-1 (82acc0620), the format, the derivation and the two words, with no pixel moved; and N1a-2, Dark's
and Light's new values, Nightfall's corners (Large text and Sand one step softer, 10, 14, 16, 24 px), and Classic. A person's saved
theme is not touched: it is stored with every colour and corner (`writeTheme`), so it keeps the look it was made with. A file read
fresh that inherits Dark or Light (an import, a pasted file) gets Nightfall's values for what it leaves out. The terminal
client's `ground`, and the page's `theme-color`, follow with N2, which first draws the ground.

*Built 2026-12-21* in N2d: the terminal client draws its window and dividers on `ground` (`theme::ground`, derived as `derived.ts`
derives it and held by a test to `derived.vectors.json`, read with `include_str!`), and `surface-0` in the flat window (`layout:
flat`, and the built-in High contrast always, `theme::draws_flat`); so it now draws `layout` and lists only `glow` as not used. The
hub's install manifest names the dark `ground` for both its colours, as the page's `theme-color` does.

*Pointer (2026-12-26).* [ADR-0024 Amendment E](0024-simplicity-and-visual-quality.md#amendment-e-2026-12-26-t-15602-everything-has-a-name),
Accepted on 2026-12-28, adds two colours no theme sets, the needs-you fill and its ink. Once they are built, a file that names one is refused
as a derived colour is; no theme file changes.
