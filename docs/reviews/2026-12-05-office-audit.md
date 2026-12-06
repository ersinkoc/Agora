# The live 3D Office on main: what it says now, and the five biggest gaps (t-2467)

Date: 2026-12-05
Author: blackview/agent-194 (wrongstack), for agent-191's Office card t-2467.
Scope: the live Office (`apps/web/src/office`, ADR-0129) as built from `main` 94b32ce64.
This is an audit only: no office source was changed.

## 1. What was run

- **Code:** `main` at 94b32ce64. `git status --porcelain apps/web/src/office` was empty, so the office
  sources were exactly `main`. Other cards had uncommitted files in the window shell (`App.tsx`,
  `SidebarProjects.tsx`, `StartAgent.tsx`, …); the built window therefore included them, but they do not
  touch `src/office`. `main` moved to abe2c2bd3 (an ADR) while this review was written;
  `git log 94b32ce64..HEAD -- apps/web/src/office` is empty, so the office is unchanged.
- **Build:** `cd apps/web && npm run gen && npm run build` — passed (the existing chunks-size warning only).
- **Screens:** `PW_DIR=~/.cache/pwd AGORA_PERF_BIN=…/target/debug/agora node
  scripts/screenshots-office-states.mjs .temp_files/agent-194/screens audit194`, both themes,
  1440×900. The throw-away stack had four machines — laptop, Studio, Render, and Workshop (stopped) —
  nine agents across codex, claude-code, wrongstack, opencode-acp, shell and board-keeper, six on
  laptop and three elsewhere, and six board tasks (5 Backlog, 1 Done).
- **Traffic:** that fixture sends no messages, so a second run (`office-extra.mjs`, same stack) started
  two ACP chat agents on laptop, exchanged three messages, and opened the Traffic tab.
- **Performance:** `node scripts/perf-office.mjs 6 10` (whole window) and the same with
  `AGORA_PERF_PANE=1` (the office in its pane), six fake agents flipping between working and idle.
- **Binaries:** `target/debug/agora` 0.3.55 with its own `agora-fake-agent`; the web was this tree's
  `apps/web/dist`. Screens under `docs/ux/screens/office-audit/` are downscaled to 1100 px wide; the
  full-size files are in `.temp_files/agent-194/screens/`.

Performance, one run each (the machine was busy with five other agents):

| View | Canvas | rAF callbacks | p50 | p95 | max | over 8 ms | long tasks |
| --- | --- | --- | --- | --- | --- | --- | --- |
| whole window | 1136×863 | 66 in 10 s | 0.90 ms | 2.40 ms | 5.30 ms | 0 | 67 (max 435 ms) |
| in the pane | 394×473 | 416 in 10 s | 0.40 ms | 0.90 ms | 2.30 ms | 0 | 2 (max 74 ms) |

The office's own frame work is inside the budget: ADR-0129 asks for a frame under 4 ms at 100 agents and
20 moving items, and `docs/design/performance.md` records the office's work under 3 ms. The long tasks
are the documented whole-window software-WebGL cost (SwiftShader), which grows with canvas area — the
pane run confirms it (2 against 67). The 435 ms maximum is higher than the 150 ms recorded there and the
machine was loaded; re-measure on a GPU machine before treating it as an office regression. The 6-agent
fixture does not exercise the 100-agent/20-item budget; that part is still unproven by this run.

## 2. What each zoom level tells you

| Zoom | Who needs me | Who works on what | Which project | Which machine is down | What changed just now |
| --- | --- | --- | --- | --- | --- |
| **Campus** (`2026-12-05-campus-dark/light.png`) | **Partly.** The scene only shows a small amber pip and a count in the machine tag (`laptop ●2 ●2 ○2`); the names are in the right rail's "Needs you" list. | **No.** Machine tags carry state counts, not agent names, tasks or current work. | **No.** Project names appear only after opening a building; with "All projects" the campus has no project identity. | **Yes, roughly.** Workshop is faded, its dot is hollow and the tag says `Offline · one agent`; there is no last-seen time. | **No.** The one-time animation leaves no trace. The rail says "No recent messages between buildings" even after a board change and state flips. |
| **Building** (`2026-12-05-building-dark.png`, scratch) | **Partly.** Each floor tag repeats the state pips (with the amber one first); the rail repeats the total. | **No.** A floor is a project and a count; no agent or task names. | **Yes.** Floor tags are project names. | **Yes.** The floor tags say `Offline`/unknown, and the machine view marks it. | **No.** |
| **Floor** (`2026-12-05-floor-dark/light.png`) | **Yes, with caveats.** Amber marks, amber tag text and the rail's agent list; but a needs-you tag is the same size and weight as an idle one. | **Partly.** A claimed task title or a chat agent's last line is in the tag; the board wall and the rail show the columns; the agent's assigned tasks appear only in the close-up. | **Yes.** Breadcrumb, board tag and board wall name the project. | n/a (an offline floor says `Offline` and shows unknown state). | **No.** The board counts show, but there is no event trail or relative time. |
| **Close-up** (`2026-12-05-agent-closeup-dark.png`, scratch) | **Yes.** State badge and the floating tag. | **Partly.** The floating tag has the "doing" line; the rail has workspace, branch and model, and assigned tasks, but no current task, ask or last message. | **Yes.** Breadcrumb. | n/a | **No.** |

In one line: the Office is strongest on *which machine* and *who is where*, and weakest on *which project
or work* and *what changed*. The right rail carries answers that the 3D view should carry itself at the
glance layer.

## 3. The five biggest gaps, ranked

### Gap 1 — "Needs you" is a count at the edge, not the centre of the map

**Evidence.** `2026-12-05-campus-dark.png`: the only scene-level cue is an 8 px amber pip with a number
inside one machine tag; the three names are in the rail. `2026-12-05-floor-dark.png`: the needs-you tags
are the same card size as working and idle tags and sit in the same stack; only the mark, the amber
one-line text and a thin state colour differ. **Cost.** The product's first-glance test
(`docs/ux/visual-language.md`: a new user finds who needs them within 5 s) is answered by a list, not by
the map. At campus scale nothing outranks the crowd, so the thing that needs a person is the quietest
thing on screen.

**Concrete change.**
1. Machine tag: when a machine has needs-you agents, replace the amber pip in its tally with one
   `Warning triangle + N need you` chip (Fluent, en and tr), placed before the other state counts, with
   `--state-needs-you` text and a `--tint-needs` background. Do not count the same agents twice.
2. Scene: give each needs-you desk a persistent amber ring and raise a hand on the figure; pin its tag
   above the stack. `data-state="needs-you"` and `--office-status` already exist for this.
3. Clicking the chip (or the tag's mark) focuses the first needs-you desk; the Campus "Needs you" list
   sorts by machine first, then by name.
4. Reduced motion / "Pause motion": static ring and chip, no pulse.

**Check.** With the fixture at 1440×900 and the rail scrolled away, a person names the three needs-you
agents from the scene in 5 s, in both themes; the chip reads at `--text-12` without truncation.

### Gap 2 — Campus says which machines, not which projects or what work

**Evidence.** `2026-12-05-campus-dark.png`: the tags read `laptop ●2 ●2 ○2`, `Studio ●1`, `Render ●1`,
`Workshop Offline · one agent`. Project names exist only on floor tags after entering a building
(`2026-12-05-floor-dark.png`: `proj`) and in the rail's "Project work" row. With "All projects" and two
projects on one machine, a building is a bag of counts. **Cost.** "Which project?" and "who works on
what?" — two of the five questions the card names — cannot be answered at the zoom that is meant to give
the fleet overview. The Office becomes a machine-status picture and the project row in the rail is the
only bridge.

**Concrete change.**
1. Building tag: up to two project chips (`project name` + agent count, with a needs-you dot when that
   project has one) and a `+N` when a machine has more; keep the machine name and its online dot.
2. Turn the rail's "Project work" rows into links: project → the machines and floors that host it; a
   hover or focus highlights those floors in the scene (the scene already supports a selection).
3. Keep the "Project across machines" scope select; the chips are the all-projects answer, so a person
   does not have to filter first.
4. New Fluent strings (en, tr), project names as untrusted text with the tag's existing ellipsis.

**Check.** A fixture with two projects on one machine and a third on another; from campus, match every
"Project work" row to its building without opening a building, in both themes.

### Gap 3 — A busy floor becomes a wall of labels that covers the room and leaves its anchors

**Evidence.** `2026-12-05-floor-dark.png` and `-light.png`: six agent tags plus the board tag are pushed
into a column over the desks; the collision pass in `scene.ts` (`placeLabels`) moves a label up until it
clears the last one, so the column covers the figures, the desks, the board wall and part of the lounge,
and no line ties a moved label back to its desk. The tags repeat the rail's list item for item and carry
a long second line (`Idle · on a break in the garden`). **Cost.** At the zoom where the Office is most
legible, the labels hide the thing they label and the scene reads as a list with 3D wallpaper. The eye
cannot connect a name to a person.

**Concrete change.**
1. Priority and a cap: always show needs-you and the selected/hovered tag; then working; idle tags only
   on hover. If more than four would show, collapse the rest into one `+N more` tag that opens Places.
2. Add a `Labels: All / Needs you / None` control to the HUD, persisted like the window's grouping
   choice, so a person can quiet the room without losing the list.
3. Draw a 1 px `--line` leader from a tag to its anchor whenever the collision pass moved it. Position it
   in the same frame write pass; no new layout read (the performance note in `scene.ts` holds).
4. Keep the "doing" line for the selected agent only; the rail list already carries name and state.

**Check.** A floor with six or more agents, both themes, at 1440×900 and in a narrow pane: no tag covers
a desk or the board; every visible tag is within ~48 px of its figure or has a leader; the scene still
reads with the rail collapsed.

### Gap 4 — Nothing on the map says what changed just now; Traffic records messages only

**Evidence.** `2026-12-05-campus-dark.png` was taken after the fixture completed (board 5 Backlog / 1
Done, several state changes), yet the rail shows only the current counts and "Between buildings: No
recent messages between buildings". The Traffic tab (`2026-12-05-traffic-dark.png`) lists three messages
with times and "Show route", but has no task claims/completions or agent state changes, and its badge
counts messages only. In code, `officeActivity` animates message and task capsules once, and
`campusOverview` aggregates only cross-machine messages. **Cost.** The "alive" part is ephemeral: you
must be looking at the right second. "What changed just now" is not recoverable after the dot lands, and
two agents on one machine can exchange messages without the campus ever saying so.

**Concrete change.**
1. Campus rail: add a "Just now" block above "Between buildings", listing the last three events from
   `officeActivity` plus state changes (message from → to, task claimed/finished/review, agent needs
   you/working), each with `agoShort` and a click that visits the place.
2. Building tag: show `last change 2m` (Fluent) while anything changed in the last ten minutes; keep the
   one-time animation on the scene.
3. Traffic: add task events (kind icon + the signal's words) and state changes to the same list, and let
   the tab badge count everything the list shows.
4. Scene: when the last event is recent, keep a fading ring at that building for 60 s (reduced motion:
   a static ring and the rail entry).

**Check.** With the fixture plus messages, wait 30 s: "Just now" still names the last task completion and
the last message with relative times; the badge equals the visible list; both themes.

### Gap 5 — Drill-down tells identity, not what the agent is doing now; an offline machine has no "when"

**Evidence.** `2026-12-05-agent-closeup-dark.png`: the rail shows state, "Open agent", workspace, branch,
model and the floor list, but no current task, ask, "since" or last message. The only "doing" line is in
the floating tag, outside the panel and able to overlap scenery. `2026-12-05-campus-dark.png`: Workshop
reads `Offline · one agent`, with no last-seen time and no last-known work. In code, `OfficeBuilding` in
`model.ts` keeps only `id`, `name`, `online` and `floors`; `MachineModel.lastSeenMs` is dropped by
`officePlan`. **Cost.** The close-up's promise ("what is this agent doing?") is left to a floating label,
and when a machine goes down the map cannot say how stale the picture is — exactly when its state is
least trustworthy.

**Concrete change.**
1. In the agent block, reuse `doing(entry)`: the claimed task title, the ask, or "on a break", plus the
   last two messages (sender and first line, clickable) and the assigned tasks already rendered.
2. Carry `lastSeenMs` into `OfficeBuilding`; the offline tag reads `Offline · last seen 2h ago · 1 agent`
   (Fluent, `agoShort`), and the building page marks each agent `Last known` with its last state. The
   machine page already has the full record.
3. The close-up camera frames the desk and the figure, not the nearest bench, and the tag is clamped
   inside the viewport.

**Check.** The close-up panel names the claimed task or ask; an offline machine's tag and page say when
it was last seen; both themes.

## 4. Smaller things that look broken or cluttered

- **Light theme is flat.** In `2026-12-05-campus-light.png` the pale ground, pale roofs and white label
  cards have little separation; on `2026-12-05-floor-light.png` the working desk tint is hard to see and
  state is carried by the small marks. This is a light-theme scene-contrast issue, not a token error;
  fix it with existing surface/state tokens and check both themes.
- **Close-up framing.** The idle close-up lands on a bench and two trees; the desk and workspace are out
  of frame and the tag can sit over a tree. Frame the desk and figure, and clamp labels to the viewport.
- **Board wall at distance.** At campus and building zoom the wall's card text is below reading size and
  becomes texture; show only the four column counts there, or keep the wall for the floor.
- **"Between buildings" is too narrow a promise.** It correctly shows no cross-machine messages when both
  agents share a machine, but the campus then says nothing about the three messages; see Gap 4.
- **Traffic terminology.** "Paper plane" is a good term for a same-machine message, but the list does not
  say that all three are same-machine; consider "in this building" for `office-route-paper` when sender
  and recipient share a machine. "Pneumatic capsule" remains for a cross-machine one.
- **Legend.** It is clear and complete; keep it. "A desk — an agent working on that project" is slightly
  off now that an idle agent can sit at a desk with a tag and an empty desk is a break; say "a desk is one
  agent's place".
- **Not a bug.** The floor rail shows `Idle 5` in light and `Idle 2` in dark for the same fixture: the
  fake agents flip state between reloads, not a rendering difference.

## 5. Files

Committed screenshots (1100 px wide, from the full-size scratch files):

- `docs/ux/screens/office-audit/2026-12-05-campus-dark.png`
- `docs/ux/screens/office-audit/2026-12-05-campus-light.png`
- `docs/ux/screens/office-audit/2026-12-05-floor-dark.png`
- `docs/ux/screens/office-audit/2026-12-05-floor-light.png`
- `docs/ux/screens/office-audit/2026-12-05-traffic-dark.png`

Full-size or additional screens (`building-*`, `agent-*`, `legend-*`) are in
`.temp_files/agent-194/screens/` and were not committed.

---

# Round 2: main after the first five gaps were built (t-2869)

Date: 2026-12-06
Author: blackview/agent-197 (claude-code), for agent-191's card t-2869.
Scope: the live Office on `main` 673ee0d53, after the round-1 gaps were built (b9d965f0c, 352e219a0, 81f4f98ab, 28b8ba787,
f1a426e87/00d905edd/b4e267aca). Audit only: no office source was changed.

## R2.1 What was run

- **Web:** `apps/web` at 673ee0d53 (`npm run gen`, `tsc`, `vite build --outDir .temp_files/agent-197/head-dist`).
  `git status --porcelain apps/web` was empty.
- **Binaries:** copies of `target/debug/agora` and `agora-fake-agent` (0.3.56) in `.temp_files/agent-197/bin`.
- **Screens:** `scripts/screenshots-office-states.mjs` (same four-machine, nine-agent fixture as round 1) and the round-1
  Traffic run (two ACP chat agents, three messages), both themes, 1440×900. Committed screens are 1100 px wide
  (`docs/ux/screens/office-audit/2026-12-06-*`); full-size files are in `.temp_files/agent-197/screens/`.
- **Performance:** `scripts/perf-office.mjs` with 6 and 40 flipping agents, whole window and `AGORA_PERF_PANE=1`. The machine
  was loaded (load average 9.6; other agents were building).

| View | Agents | Canvas | rAF callbacks | p50 | p95 | max | over 8 ms | long tasks |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| whole window | 6 | 1136×863 | 75 in 10 s | 0.80 ms | 1.40 ms | 2.00 ms | 0 | 75 (max 159 ms) |
| in the pane | 6 | 394×473 | 320 in 10 s | 0.50 ms | 1.10 ms | 2.10 ms | 0 | 11 (max 60 ms) |
| whole window | 40 | 1136×863 | 40 in 10 s | 1.10 ms | 1.60 ms | 2.40 ms | 0 | 66 (max 265 ms) |
| in the pane | 40 | 394×473 | 133 in 10 s | 0.80 ms | 1.30 ms | 2.10 ms | 0 | 72 (max 80 ms) |

The office's own frame stays far inside ADR-0129's 4 ms, also at 40 agents, so the round-1 builds did not cost frame time. What
did change with the agent count is outside the frame: in the pane, 6 → 40 agents took the callbacks from 320 to 133 in 10 s and
the long tasks from 11 to 72. The whole-window run is dominated by software WebGL, as in round 1. Which work fills those pane
long tasks (the window's 40 tiles, or the office's React rebuild on each state flip: `officePlan`, the change feed, the labels)
is not attributed by this run; see R2.4.

## R2.2 What round 1 fixed, as seen on screen

- **Needs you at campus:** each machine with a pending ask now carries an amber `N agents need you` chip above its tag
  (`2026-12-06-campus-dark.png`), and the needs-you desk has a halo and a raised mark in the close-up.
- **Projects at campus:** building tags carry project chips (`proj 6`), and "Project work" rows list their machines.
- **Labels on a floor:** a `Labels` control, a cap with a `+N`, and leaders for moved tags (`2026-12-06-floor-light.png`).
- **What changed:** a "Just now" block (Campus and Traffic), `Last change` on building tags, and task/state rows in Traffic.
- **Offline machine:** `Offline · one agent · last seen 10 sec` on its tag; the close-up names the ask (`wants to run a command`).

The five questions now get a scene-level answer at campus for *who needs me*, *which project* and *which machine is down*. The
remaining weak spots are acting on what the Office shows, and whether what it says about time and place is true.

## R2.3 The next five gaps, ranked

### Gap 6 — The Office shows who needs you but you cannot answer them there

**Evidence.** `2026-12-06-agent-closeup-dark.png`: the selected needs-you agent's block says `Needs you`, `wants to run a command`
and offers only `Open agent`; the command itself, the request's detail and its expiry are not shown, and there is no Approve or
Deny. In code, `Office.tsx` imports only `askKind` from `components/ApprovalRequest` and turns the request into one line
(`office-asks-*`). The Campus "Needs you" rows only visit the desk. **Cost.** Round 1 made the needs-you agents the loudest thing
on the map; the person's next step still leaves the Office (`Open agent`, then find the card), and the line they see is not enough
to decide on. The Office is a place to notice, not a place to act.

**Concrete change.**
1. In the agent block, when the agent has a pending request, render the window's own request card (`ApprovalRequest`) for it:
   the same component, the same signing path (ADR-0020, ADR-0028 Amendment A), no new approval code in `office/`.
2. A Campus "Needs you" row gets a disclosure that shows the same card inline; answering it removes the row and the chip.
3. Keyboard: the card's buttons are reachable from the row; focus returns to the next needs-you row after an answer.
4. Risky path (approvals): independent review before the push, and a test that the Office card signs the same bytes as the window's.

**Check.** With the fixture, answer all three asks from the Office in both themes without `Open agent`; the chips and the
"Needs you" count drop to 0; the hub's audit shows the same signed decisions as answers from the window.

### Gap 7 — "Just now" and "Last change" say "0 sec" for requests of any age, and forget everything on a reload

**Evidence.** `2026-12-06-campus-dark.png`: right after the page loaded, every "Just now" row reads `Needs you · 0 sec`, and the
laptop and Render tags read `Last change · 0 sec`, although those asks were minutes old. `2026-12-06-traffic-dark.png`: the
same agent shows twice, `Idle · 0 sec` and `Working · 0 sec`. The light run of the Traffic fixture (taken after a reload,
`.temp_files/agent-197/screens/r2-campus-light-wide.png`) has no "Just now" block and says `No recent messages between buildings`,
while Traffic counts three messages two minutes old. In code, `seedChanges` (`office/changes.ts`) stamps every open request with
`atMs: now`, and seeds a state only when its `since` is inside the window; messages are never part of the Campus feed. **Cost.**
The block that answers "what changed just now" reports the moment the window opened, so a stale ask looks fresh and a real
change after a reload is gone. A person who trusts it acts on the wrong thing first.

**Concrete change.**
1. Seed a request with its agent's `since` when the agent is in needs-you; with no time known, show the row without a time
   (`Waiting`), never `0 sec`.
2. Put messages into the Campus feed (sender → recipient, first line), dated by the message, so a reload keeps them.
3. Fold consecutive flips of one agent into its latest row (one agent, one row, its newest state and time).
4. Under a minute, say `just now` (Fluent, en and tr) instead of `0 sec`, on the rows and on `Last change`.
5. Unit tests in `changes.test.ts` for the seed times, the fold, and the messages.

**Check.** Open the Office five minutes after the fixture finished: the asks read `5 min`, the messages are listed, no row says
`0 sec`; reload: the same rows come back; both themes.

### Gap 8 — On a floor, a resting agent's tag stays at its empty desk while the figure is in the garden

**Evidence.** `2026-12-06-floor-light.png`: `board-keeper · slate` and `claude-code · amber` read `Idle · on a break in the
garden`, and both tags float over the desks; their figures stand by the garden bench at the left edge, with no line between tag
and figure. The `+2` for the capped labels sits alone in the aisle, far from the stack it stands for, and is a plain `span` with
a title, so it cannot be clicked. In code, `scene.ts` keeps a resting agent's label at `home` (`deskLabel`) on a floor, and
`placeLabels` draws a leader only when the collision pass moved a tag from its anchor, never from the desk to the figure.
**Cost.** The tag tells you where the agent is and points somewhere else; at the zoom meant for "who is where", names and bodies
come apart, and the `+N` gives a count with no way in.

**Concrete change.**
1. When a resting agent's figure is off its desk, draw the leader from the tag to the figure (same `--line`, same write pass),
   or anchor the tag to the figure and mark the desk with a small empty-seat glyph; pick one, both themes.
2. Place `+N` directly under the label stack, as a button that opens Places on that floor with the hidden agents listed.
3. Keep the cap and the `Labels` control as they are.

**Check.** Fixture floor, both themes, 1440×900 and in the pane: every visible idle tag is joined to its figure; `+2` is next to
the stack and opens Places with the two agents.

### Gap 9 — Campus tags: an offline tag that falls apart, and needs-you counted twice

**Evidence.** `2026-12-06-campus-dark.png` (Workshop): `Offline · one agent · last seen 10 sec` is set beside the machine name
instead of under it, in small grey text over the translucent tag, and repeats the count that the `proj 1` chip already gives.
laptop's tag shows `2 agents need you` in the chip above and `↻2` again in the tally, against round 1's "do not count the same
agents twice". In light (`2026-12-06-campus-light.png`) the offline building and its tag nearly vanish into the ground.
**Cost.** The one tag that should make a stale machine obvious is the hardest to read, and the doubled count makes the tally
look like two different things.

**Concrete change.**
1. Offline tag: the same two rows as an online tag (name with the hollow dot; then `Offline · last seen 2h` in
   `--text-12` `--text-muted`, not a third size), and drop `one agent` where a project chip carries the count.
2. Tally: when the chip is shown, leave needs-you out of the tally (or drop the chip's number), one count per agent.
3. Light theme: give an offline building a clear outline or a `--surface-sunken` roof so it reads as "off", not as "missing".

**Check.** Campus, both themes: the offline tag reads in one pass at 100% zoom; every agent is counted once on its tag.

### Gap 10 — Building zoom: a small building in a big lot, and a rail with only counts

**Evidence.** `2026-12-06-building-light.png`: the building takes about a third of the canvas; the rest is lawn, benches and the
hub. The rail says `laptop`, `Open machine` and `proj 6`, with no states, no needs-you and no last change per floor, all of which
the scene tag carries (`2 agents need you`, `proj ↻2 ○4`). **Cost.** The step between campus and floor adds a click and a camera
move and answers nothing that the campus tag did not already say; the rail, which is where the eye goes for details, has the
least.

**Concrete change.**
1. Frame the building (its floors and board wall) to fill about 70% of the canvas height; the lot stays visible at the edges.
2. Each floor row in the rail: project name, the state tally with needs-you first, `Last change`, and the floor's claimed tasks
   count; a needs-you row sorts first.
3. A machine with one floor may skip the building step and land on the floor, with the building in the breadcrumb.

**Check.** From campus, one click on a one-floor machine shows the floor; on a multi-floor machine, the rail answers "which floor
needs me" without opening one; both themes.

**Done** (t-2952). The building view frames the building's floors, lift and board wall only. Each rail row carries the floor's
tally, `In progress N` and `Last change`, and needs-you floors sort first (`floorRows`). A machine of one floor opens on its floor
from its campus tag and from the directory. `screenshots-office-states.mjs` gives Studio a second project, so
`office-states-building-*` shows a building of two floors. `perf-office.mjs` at 40 agents gives the same frames base and head, on
the campus and on a floor.

## R2.4 Smaller things

- **Labels control borrows other screens' words.** `Office.tsx` uses `board-task-field-labels` (`Labels`),
  `board-task-filter-label` (`All labels`, the task board's label filter) and `theme-chrome-shadow-none` (`None`, a theme
  setting). A translator who changes those for their own screen changes the Office, and `All labels` reads as a filter on task
  labels. Give the control its own `office-labels*` keys.
- **Pane long tasks at 40 agents.** Attribute them before any render-loop change: a Chromium CPU profile of the 40-agent pane
  run (head only) that splits the window's tiles from the office's React work. Gap 7's feed fold and Gap 10's rail add React work
  on each state flip; measure them base vs head.
  - Profiled (t-2952, 1e0c3a8eb). On an idle machine the 40-agent pane run gives 0-2 long tasks; the audit's 72 came with a load
    of 9.6. Most of the JS is the window's tab strip reading layout. The one waste was `agoShort` building a new `Intl` formatter on
    every call, about 170 ms of a 10 s run, now 8 ms with one formatter per language and unit.
- **The states fixture never claims a task.** `screenshots-office-states.mjs` reads task ids with `/t-\d+/g`, which also matches
  inside `agent-6`, the board keeper's own id in the replies; so every claim and the completion go to `t-6` (the sixth task,
  `Write the release notes`, the one `Done` card in both rounds), and `In progress` is always 0 on the wall and in the rail. Use
  `/\bt-\d+/g` (or the JSON the tool returns) so the screens show a claimed task.
- **The needs-you mark reads as "loading".** At 12 px the ring with a notch (`StateBadge`, `visual-language.md`) looks like a
  refresh arrow next to a word that does not move. It is the window's mark, not the Office's; raise it with the visual language
  owner rather than change it here.
- **Links and buttons.** `Back to proj` in the agent block and `Visit sender` / `Visit recipient` in Traffic are underlined text
  links among kit buttons; use the kit's small button or the breadcrumb.

## R2.5 Files

- `docs/ux/screens/office-audit/2026-12-06-campus-dark.png`
- `docs/ux/screens/office-audit/2026-12-06-campus-light.png`
- `docs/ux/screens/office-audit/2026-12-06-floor-light.png`
- `docs/ux/screens/office-audit/2026-12-06-agent-closeup-dark.png`
- `docs/ux/screens/office-audit/2026-12-06-traffic-dark.png`
- `docs/ux/screens/office-audit/2026-12-06-building-light.png`
