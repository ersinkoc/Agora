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

# Round 3 (2026-12-06, t-3100)

## R3.1 What was run

- **Web:** `apps/web` at e163cf57b, built from a `git archive` export (`npm run gen`, `tsc`, `vite build`), so no uncommitted work
  in the shared folder was in it. It has round 2's builds: t-2949 (c494e4865), t-2950 (360a64056), t-2951 (655ca7e6a), t-2952's
  pieces on main (9a21d4c1e and before) and t-3012 (636da3876).
- **Binaries:** the same 0.3.56 `agora` and `agora-fake-agent` copies as round 2 (all the round-2 work is in the window).
- **Screens:** `scripts/screenshots-office-states.mjs` (four machines, one offline, ten agents) and the round-1 Traffic run (two ACP
  chat agents, three real mesh messages), both themes, 1440×900. The answer-in-Office flow ran in the real window with four agents
  asking (t-2950's check, rerun for t-3012): Answer from a Campus row, Allow after the dwell, the focus on the next row, then Deny in
  the close-up. Committed screens are 1100 px wide (`docs/ux/screens/office-audit/2026-12-06-r3-*`).
- **Performance:** `scripts/perf-office.mjs`, 6 and 40 flipping agents, whole window and in the pane. The machine was loaded (load
  average 10 to 14, other agents building and testing).

| View | Agents | Canvas | rAF callbacks | p50 | p95 | max | over 8 ms | long tasks |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| whole window | 6 | 1136×863 | 95 in 10 s | 0.70 ms | 1.40 ms | 2.10 ms | 0 | 95 (max 140 ms) |
| in the pane | 6 | 394×473 | 119 in 10 s | 0.80 ms | 3.00 ms | 8.90 ms | 1 | 101 (max 239 ms) |
| whole window | 40 | 1136×863 | 74 in 10 s | 0.80 ms | 1.20 ms | 1.30 ms | 0 | 75 (max 124 ms) |
| in the pane | 40 | 394×473 | 61 in 10 s | 1.20 ms | 2.30 ms | 4.00 ms | 0 | 88 (max 174 ms) |

The Office's own frame stays inside ADR-0129's 4 ms at p95 in every run; the one 8.9 ms callback and the long tasks came with the
load (round 2's profile, t-2952, found 0 to 2 long tasks for the 40-agent pane on an idle machine). Round 2 did not cost frame time.

## R3.2 What round 2 fixed, as seen on screen

- **Answer in the Office:** each Campus "Needs you" row has Answer, which opens the window's own request card in place; the close-up
  shows the card with Deny and Allow (`2026-12-06-r3-agent-closeup-dark.png`). After an answer the focus moves to the next row.
- **True times:** rows say `just now` or a real age. A request the window saw arrive keeps that age; after a reload its row has no age,
  because the snapshot carries no time for an agent's state (`view.ts` starts every snapshot agent at `sinceMs: 0`; only a live
  `agentStateChanged` sets it), so `seedChanges` marks it undated (t-3114 found this; see R3.4).
- **Messages in "Just now":** the three Traffic messages are rows on Campus, sender → recipient with their first line
  (`2026-12-06-r3-campus-messages-light.png`).
- **Tags:** an offline machine reads `Offline · last seen 12 sec` on its own line under the name; a tag with a needs-you chip no
  longer counts those agents again; a resting agent's tag stays at its desk with a leader to the figure.
- **Building zoom:** the rail lists each floor with its counts, the work in progress and the last change (`2026-12-06-r3-building-light.png`).

The Office now answers *who needs me* and lets the person answer there. What it still does badly is put the live picture first, say
what each agent is doing in its lists, and use the person's words.

## R3.3 The next five gaps, ranked

### Gap 11 — Campus puts a link and four counters above what is happening now

**Evidence.** `2026-12-06-r3-campus-dark.png`, 1440×900: the Campus pane starts with the GitHub row, then the project picker, then
four tiles (Online buildings, Working, Idle, Needs you), then the "Needs you" rows, then "Project work". "Just now", the one block
that says what changed, starts at y≈830 and shows one row before the fold. The "Needs you" tile repeats the length of the list right
under it, and "Online buildings 3 of 4" repeats the scene, where the offline house is drawn grey with its own tag. In code,
`Office.tsx` draws the GitHub row (`office-provider`) above `CampusOverview`, whose sections are metrics → needs you → project work →
just now → between buildings. **Cost.** The pane a person keeps open to watch the fleet shows counters and a link; what moved has to
be scrolled to. **Change.** Order Campus as: "Needs you" (with Answer), "Just now", "Project work", "Between buildings". Fold the
four tiles into one line under the pane's tabs (`3 of 4 buildings · 3 working · 1 idle`), dropping the needs-you tile that the list
already counts. Move the GitHub row to the end of Campus (it stays the way into the GitHub pane).

### Gap 12 — The close-up asks for a decision before it says what the agent was doing

**Evidence.** `2026-12-06-r3-agent-closeup-dark.png`: the request card comes first, then `Back to proj`, then Workspace, Branch, model
and parent; the agent's task (`office-assigned`) and its last messages (`office-agent-messages`) come only after those, above the
floor's agent list, and the line of what it does now is hidden while it asks (`agentNow` is `undefined` when `agentAsks` is set). Nothing says how
long the request has waited, though `changes.ts` knows it (`askedAt`, t-2949). **Cost.** Since t-2950 the close-up is where a person
says Allow; the facts that make a command make sense (the task, what the agent just said, how long it has been stuck) are below the
fold or absent. **Change.** Under the card, in this order: `Waiting 3 min` (from the request's `askedAt`, the same words as the
"Just now" row), the task it holds, its last message; then Workspace and Branch. Keep the card's own text and guard as they are
(T44); the added lines are above nothing a person clicks, so they move no card.

### Gap 13 — Places lists every agent's state but not what it is doing, and its "Idle" chip counts something else

**Evidence.** `2026-12-06-r3-floor-dark.png`: on the floor the tags say `Needs you · wants to run a command` and `Working`, but the
Places rows say only `Idle`, `Working`, `Needs you`, so the readable list carries less than the scene. Above it, the `Idle 1` chip
counts agents on a break in the garden (`PlaceSearch`: `place.break`) while the list shows two idle agents on this floor alone. **Cost.**
The list is where a person reads a busy floor (the scene caps tags at four); it cannot tell them which task each agent is on, and
the chip contradicts the rows. **Change.** Give each Places agent row the same second line as its desk tag (`doing()`: the request,
the task, the last thing it said, or its time in the state), truncated with an ellipsis. Name the chip `On a break` (the scene's own
`office-on-break`), or make it count idle agents if it is meant as the state.

### Gap 14 — Traffic names the scene's props, and its number only grows

**Evidence.** `2026-12-06-r3-traffic-dark.png`: each message is headed `Paper plane` or `Pneumatic capsule`
(`office-route-paper`, `office-route-capsule`, `Traffic.tsx`), the animation that carries it, not where it went. The tab badge is
`messages.length + changes.length` (`Office.tsx`), so `Traffic 5` grows with every state flip and never means "new". `Visit sender` and
`Visit recipient` are still underlined links next to a kit button (R2.4). **Cost.** A person reads the props of the 3D scene as
jargon, and a badge that never goes down teaches them to ignore it. **Change.** Head each message with where it went: `In laptop` or
`laptop → Studio` (the legend can still say that a paper plane flies inside a building and a capsule between them). Count in the
badge only what arrived since the Traffic pane was last open, and drop it at 0. Make Visit sender and Visit recipient kit buttons.

### Gap 15 — "Labels: All" is not all, and a tag's counts need a hover to read

**Evidence.** `2026-12-06-r3-floor-dark.png`: `Labels: All` shows four tags and a `+2`, because `officeLabels` caps every mode at
`LABEL_LIMIT` (4); the two left out are the idle agents. `2026-12-06-r3-campus-dark.png`: a building tag ends in bare marks, `● 2 ○ 2`.
Their words (`2 working`) are there for a screen reader and as a hover title (`Tally`, `office-tally-*`), but on screen only the
legend's last line, closed by default, says which mark is which, and the needs-you ring still reads as a loading spinner at 12 px
(R2.4). **Cost.** "All" promises every agent and hides some; the campus tag's most useful numbers need a hover or the legend.
**Change.** Call the capped option what it does (`Busiest four`, the default) and let `All` draw every tag, with the leaders keeping
them apart (perf-office at 40 agents before and after, since it adds DOM to the label pass). On a campus tag, write the words after
the marks while the tag has room (`2 working · 2 idle`), keeping the marks alone when it does not.

## R3.4 Smaller things

- **"Just now" cuts a message mid-word.** `ChangeList.tsx` shows `visible(text).slice(0, 80)` with no ellipsis, so a row reads
  `The quota numbers differ fr · just now` (`2026-12-06-r3-campus-messages-light.png`); `slice` can also split a surrogate pair.
  Cut on a code point with `…`, or let CSS clamp the line.
- **Links among buttons, again.** `Open machine` (building rail) and `Back to proj` (close-up) are still underlined links (R2.4).
- **Message rows wrap the names.** On Campus, `acp-chat · mint → acp-chat · amber` takes two lines before the text; put the route on
  one line and let the names ellipsize.
- **A reload forgets how long every state has lasted.** The window's snapshot of an agent has no state time, so after a reload the
  close-up's `Waiting 3 min` (Gap 12, t-3114), the "Just now" request rows and the desk tags' `for 12 min` are blank until the agent's
  state changes again. Filling it needs the time on the snapshot's agent (a schema field, so an ADR and the maintainer's OK).
- **Two agents with one name.** The fixture has `wrongstack · rose` on Render and `claude-code · rose` on Studio, and the Needs you
  rows tell them apart only by the line under the name. The colour word is the window's; worth a look by whoever owns agent names.

## R3.5 Files

- `docs/ux/screens/office-audit/2026-12-06-r3-campus-dark.png`
- `docs/ux/screens/office-audit/2026-12-06-r3-campus-messages-light.png`
- `docs/ux/screens/office-audit/2026-12-06-r3-floor-dark.png`
- `docs/ux/screens/office-audit/2026-12-06-r3-agent-closeup-dark.png`
- `docs/ux/screens/office-audit/2026-12-06-r3-traffic-dark.png`
- `docs/ux/screens/office-audit/2026-12-06-r3-building-light.png`

# Round 4 (2026-12-06, after the phone pass)

## R4.1 What was run

- **Web:** `apps/web` at 50dc5c693 (rounds 1 to 3, t-3114's waiting time and the phone Office), built from a `git archive` export,
  so no uncommitted work in the shared folder was in it.
- **Binaries:** the same 0.3.56 `agora` and `agora-fake-agent` copies as rounds 2 and 3.
- **Screens:** `scripts/screenshots-office-states.mjs` (four machines, one offline, ten agents, a project board with tasks in
  progress) in both themes, 1440×900; and a run with real work in it: two ACP chat agents on one project that wrote three files into
  their workspace and sent each other three mesh messages, shown in the window and in every Office zoom (Campus, the floor, the
  close-up, Traffic). The run also asked an agent for a lease (`mcp lease_acquire`); no lease reached the window's events, so leases
  are not ranked below (R4.4). Committed screens are 1100 px wide (`docs/ux/screens/office-audit/2026-12-06-r4-*`).
- **The question asked:** the maintainer's wish was "the live Office much better, alive with the fleet's real work". Rounds 1 to 3
  made it say who needs the person and let them answer; this round looks for the work itself: what the agents changed, what they hold
  and do not move, and what waits for them.

## R4.2 What round 3 fixed, as seen on screen

- **Campus puts the live picture first** (Gap 11): "Needs you" with Answer, then "Just now", "Project work", "Between buildings",
  and GitHub last; the counters are one line (`3 of 4 buildings online · 3 working · 1 idle`) (`2026-12-06-r4-campus-dark.png`).
- **The close-up says what the agent was doing** (Gap 12): under the card, `Waiting 3 min`, the task it holds and its last message.
  In the states fixture, which the window reads from a snapshot, the wait is blank (`2026-12-06-r4-agent-dark`, not committed): the
  snapshot carries no time yet, the gap the state-time supplement closes (below).
- **Places rows carry the desk tag's second line** (Gap 13): `board-keeper · slate — Add the usage chart`, `codex · mint — wants to
  run a command`; the chip reads `On a break 4` (`2026-12-06-r4-floor-light.png`).
- **Traffic says where a message went** (Gap 14), its badge counts only what is new, and Visit sender and Visit recipient are buttons.
- **Tags say their counts in words** (Gap 15): `2 working · 2 idle` on a campus tag; `Labels: Busiest 4` is the capped default and
  `All` draws every tag.
- **A reload keeps the ages** once the state-time supplement is on main (approved 5e4663ed5; schema step reviewed, build step in
  review): the close-up's `Waiting 3 min`, the desk tags' time and the dated "Just now" rows.

The Office now shows who needs the person and what each agent is doing. What it still leaves out is what the work *produced*, work
that has *stopped*, and what is *waiting for* an agent.

## R4.3 The next five gaps, ranked

### Gap 16 — The Office never shows what the work changed

**Evidence.** `2026-12-06-r4-window-dark.png`: after the two agents wrote three files, every window tile says `3 files changed` and
the agent list says `±3`. In the Office (`2026-12-06-r4-floor-messages-dark.png`, `2026-12-06-r4-agent-closeup-light.png`) the same
agents read `Idle · on a break in the garden`, and nothing at any zoom says that their workspace holds changes: the close-up lists
Workspace, Branch and model, Places and the tags carry the state and task. In code, `filesChanged` (`office/model.ts`, the files with
uncommitted changes in the agent's workspace) is read by the window's pane header and tiles (`layout/builtinPanels.tsx`) and by no
file under `office/`. **Cost.** The one fact that says the fleet did real work, and what the person may want to look at or commit,
is in the window and absent from the view meant to show the fleet's work. **Change.** In the close-up, a line `3 files changed in
proj` (the workspace's changes, not the agent's: two agents in one workspace show the same count) with a button that opens the
window's Changes for that agent, as the pane header's chip does. On a floor, the desk tag's second line ends in `· 3 files`, and the
building rail's floor rows count the floor's changed workspaces. No new data: the window already holds the count.
**Built (t-3325):** the desk tag and the Places row end in `· 3 files`, and the close-up says `3 files changed in its workspace` with
Open changes (the window's Changes beside the agent) (`2026-12-06-g16-closeup-dark.png`, `2026-12-06-g16-floor-light.png`). The
building rail's count is left for later; its rows already carry a floor's work in progress.

### Gap 17 — Work that stopped looks like rest

**Evidence.** `2026-12-06-r4-floor-light.png`: the board counts `In progress 2` (`Add the usage chart`, `Update the install guide`),
and the agent holding both, `board-keeper · slate`, is `Idle`. Its tag reads `Idle · Add the usage chart`, the same grey as the
agents on a break, and Campus's "Just now" lists both tasks as `In progress · just now` (`2026-12-06-r4-campus-dark.png`). Nothing says
that a task in progress has nobody working on it. **Cost.** A stalled task is the second thing a person watching a fleet needs to
see (after a request): it is work that will not finish on its own, and the Office draws it as calm. **Change.** An agent that is idle
while it holds a task in progress gets a `Stalled` mark on its tag and its Places row (`Stalled · Add the usage chart · 12 min`, the
time from the state-time supplement), and Campus gets a "Stalled" group under "Needs you" with Open agent. A task that stays in
progress with no holder running counts too. It builds after the state-time build step, which gives the minutes after a reload.
**Built (t-3325):** an online agent that is idle while it holds a claimed task reads `Stalled · Add the usage chart · 12 min` on its
tag (in full ink, not the rest's grey) and `Stalled · …` in Places; its close-up says `Idle for 12 min while a task it holds is in
progress`; Campus lists it under "Stalled", after Needs you and below every request card (`2026-12-06-g17-campus-dark.png`,
`2026-12-06-g17-floor-light.png`). The minutes come from the agent's state time, which survives a reload once the state-time build
step is in. A task in progress whose holder is not running is left for later (built in round 5: Campus lists it under "Stalled").

### Gap 18 — Mail waiting for an agent is not in the Office

**Evidence.** `2026-12-06-r4-window-dark.png`: `acp-chat · amber`'s tile says `3 unread` (amber), the three mesh messages it has not
read (ADR-0147 Amendment A). In the Office, its close-up lists those messages under "Recent messages" and its tag says `Idle`: nothing
says it has not read them (`2026-12-06-r4-agent-closeup-light.png`). `unreadMessages` is read by `components/AgentTile.tsx` and by
nothing under `office/`. **Cost.** "Traffic" shows mail moving between agents but not whether it arrived; an idle agent with three
unread messages is work waiting, and the person cannot see it to wake the agent. **Change.** A `3 unread` chip on the agent's tag and
Places row, in the window's amber and words, and a line in the close-up (`3 messages not read yet`) with the window's own way to prompt
the agent to read its inbox where the window offers it. On Campus, the building tag counts agents with unread mail only when there are
any.
**Built (t-3326):** `3 unread` on the tag and the Places row, and in the close-up `3 Team chat messages it has not read yet` with
Show them in Team chat; a campus tag counts its agents with unread mail (`2026-12-06-t3326-floor-dark.png`,
`2026-12-06-t3326-closeup-light.png`).

### Gap 19 — On a phone, a close-up's Answer is under the fold

**Evidence.** `2026-12-06-phone-office-answer-light.png` and `-dark.png` (the phone pass, `docs/reviews/2026-12-06-office-phone-audit.md`):
at 360×780 a close-up's Answer sits below the scene and the agent's lines; a person who opened the Office to answer has to scroll for
it, while Campus's rows show Answer at once. **Cost.** The phone Office's one action is the one a person must look for. **Change.**
On the phone, put the close-up's Answer (and the agent's `Waiting 3 min`) in a bar at the bottom of the screen above the dock, as the
agent screen's own Allow and Deny bar is, while the agent asks; nothing moves on the desktop.
**Built (t-3326):** on a phone the close-up's Answer and its wait sit in a bar at the foot of the screen while the agent asks
(`2026-12-06-t3326-phone-closeup-dark.png`, `-light.png`).

### Gap 20 — The floor's board tag is bare marks

**Evidence.** `2026-12-06-r4-floor-light.png`: the board on the wall is tagged `Project board ▪3 ▪2 ▪0 ▪1`, four coloured squares and
numbers. Their words (`3 to do, 2 in progress, 0 in review, 1 done`) are in the tag's `aria-label` (`BoardTag`, `Office.tsx`), but on
screen only the colour says which is which, and the Places "Project board" columns below say it in words. Gap 15 gave the campus tags
words; this tag was left out. **Cost.** The board is where the floor's work is, and its tag needs the legend to read. **Change.** The
same rule as Gap 15: write `3 to do · 2 in progress · 1 done` while the tag has room (leaving out a column at 0), the marks alone
when it does not.
**Built (t-3326):** the tag reads `3 in backlog · 2 in progress · 1 done` while the stage has room.

## R4.4 Smaller things

- **Leases are not in the Office.** (Corrected after the run: the lease did reach the window. The run looked for it in the wrong
  place; the window lists it under the project's Workspaces → Locked files.) The Office showed none. **Built (t-3339):** a floor
  lists its project's locked files with their holders, and a close-up lists the files its agent holds
  (`2026-12-06-t3339-floor-dark.png`, `2026-12-06-t3339-closeup-light.png`).
- **Machine load is not in the Office.** The window's machine rows know CPU, memory and disk; the Office draws a machine as a building
  with no sign of load. Not ranked without a screen that shows load mattering.
- **Two agents with one name** (R3.4): not a defect, checked after the round. The two names differ by their kind
  (`wrongstack · rose`, `claude-code · rose`); only the colour word repeats, and two agents whose names would read the same get their
  number after it (`shell · rose 2`, `net/view.ts`'s tiles). Closed.
- **The message route ellipsizes the recipient** on Campus (`acp-chat · mint → acp-chat · am…`); with two agents of one kind, the
  colour word that tells them apart is the part cut.

## R4.6 Performance after round 4's builds

`scripts/perf-office.mjs`, base 50dc5c693 (before round 4) against head beaef58a6 (G16–G20, the locked files, the state time), each
built from a `git archive` export; 6 and 40 flipping agents for 10 s; the whole window, the pane, and the narrow stage at 360×780
(`AGORA_PERF_NARROW=1`). A perf window on blackview (no cargo, load average falling from 10 to 6).

| View | Agents | Canvas | base p95 / max | head p95 / max | over 8 ms (base → head) | long tasks (base → head) |
| --- | --- | --- | --- | --- | --- | --- |
| whole window | 6 | 1136×863 | 1.20 / 3.30 ms | 1.00 / 5.00 ms | 0 → 0 | 92 → 103 (max 126 → 116 ms) |
| in the pane | 6 | 394×473 | 0.70 / 3.70 ms | 0.70 / 4.40 ms | 0 → 0 | 0 → 1 (50 ms) |
| narrow 360×780 | 6 | 360×461 | 0.60 / 1.50 ms | 0.60 / 2.10 ms | 0 → 0 | 0 → 0 |
| whole window | 40 | 1136×863 | 1.20 / 1.40 ms | 1.00 / 1.10 ms | 0 → 0 | 78 → 75 (max 127 → 125 ms) |
| in the pane | 40 | 394×473 | 1.00 / 8.40 ms | 1.00 / 7.70 ms | 2 → 0 | 15 → 5 (max 58 → 54 ms) |
| narrow 360×780 | 40 | 360×461 | 0.60 / 1.80 ms | 0.60 / 1.80 ms | 0 → 0 | 0 → 0 |

The Office's own frame stays inside ADR-0129's 4 ms at p95 in every run, base and head alike. The whole window's long tasks are about one
per frame in both: the headless browser's software WebGL drawing a full-size canvas (rounds 2 and 3 saw the same), not round 4's
work. Round 4 changed what the tags and lists say, not the frame loop, and costs no frame time.

## R4.5 Files

- `docs/ux/screens/office-audit/2026-12-06-r4-campus-dark.png`
- `docs/ux/screens/office-audit/2026-12-06-r4-floor-light.png`
- `docs/ux/screens/office-audit/2026-12-06-r4-floor-messages-dark.png`
- `docs/ux/screens/office-audit/2026-12-06-r4-agent-closeup-light.png`
- `docs/ux/screens/office-audit/2026-12-06-r4-window-dark.png`
- `docs/ux/screens/office-audit/2026-12-06-phone-office-answer-light.png`, `-dark.png` (the phone pass)

# Round 5 (2026-12-06, small steps)

Round 4's leftovers and what its runs showed, each built and pushed on its own.

- **A message row cut the colour word.** On Campus, `acp-chat · mint → acp-chat · am…` cut the recipient's colour, the part that
  tells two agents of one kind apart. Each name now shortens its kind and keeps its colour word: `acp-c… · mint → acp-c… · amber`
  (`ChangeList.tsx` `MessageRoute`; a reader and the hover title get the whole route) (`2026-12-06-r5-route-dark.png`,
  `2026-12-06-r5-route-light.png`).
- **A crashed holder keeps its task, and the Office already says so.** A run in which an agent claimed a task and then crashed
  (`crash`, the fake agent's exit) left the task in progress; the node restarted the agent, which came back idle and still holding the
  task, so it reads `Stalled` (Gap 17). An agent stopped by a person gives its tasks back (the board shows them in the backlog). A task
  whose holder has ended and stays held (`ownerEnded`) did not appear in these runs, so Campus lists no such task until a run shows one.
- **The building rail counts what each floor changed** (Gap 16's rail, left over in round 4): a floor's row ends in its workspaces'
  changed files, each workspace counted once (`In progress 2 · 1 file`, `model.ts` `floorChangedFiles`)
  (`2026-12-06-r5-rail-files-light.png`).
- **A Needs you row says what the agent asks.** Campus's rows named the agent and where it is (`codex · mint`, `laptop · proj`); four
  rows read alike until one was opened. Each row now says what its agent's first request asks, in full ink above where it is:
  `wants to run a command` (`CampusOverview.tsx`, the same words as the desk tag). The words change only with the requests, which the
  answer guard's key already holds, so no card moves without its dwell starting again (T44) (`2026-12-06-r5-needs-ask-dark.png`,
  `2026-12-06-r5-needs-ask-light.png`).
- **"Just now" repeated "Needs you".** With four agents asking, two of Campus's four "Just now" rows were `codex · mint — Needs you`,
  the list right above. The feed now leaves out an agent's turn to needs-you and its requests while "Needs you" lists it; they come back
  as history once it leaves the list (`changes.ts` `notListed`), and the rows go to the work and the messages
  (`2026-12-06-r5-just-now-dark.png`, `2026-12-06-r5-just-now-light.png`).
- **"Needs you" kept no order and no wait.** Campus listed the agents that ask by building and floor, so with more than four the ones
  shown first were not the ones that had waited longest, and no row said for how long. The rows now follow the window's own order
  (`attentionList`: the request that runs out first, then the longest wait), and the place line ends in the wait from a minute on
  (`laptop · proj · 3 min`, the close-up's time: the first request's own, else since the agent began to need you). That line is one line
  whose place shortens first, so the minutes never change a row's height and move no card (T44); a new order changes the guard's key
  (`2026-12-06-r5-needs-wait-dark.png`, `2026-12-06-r5-needs-wait-light.png`).
- **A desk tag says how long its agent has waited too** (`Needs you · wants to run a command · 3 min`), the same time as its Campus row,
  so a floor shows who has waited longest. The floor's Places rows leave the time out: their one line beside the state would cut what
  the agent asks first (`2026-12-06-r5-desk-wait-dark.png`).
- **An agent that waits in its terminal with no request** the window holds (the second group of the window's order) has its wait too, on
  its Campus row's place line and on its desk tag; its row has no words of a request and no Answer. A long place on that line is cut with
  its whole text in the hover title.
- **Where a held task stands.** A close-up listed the tasks its agent holds by title alone. A task's checkpoint (ADR-0156: the holder's
  record of where the work stands, on a machine's own board) now shows under it: `Checkpoint (just now): The chart draws daily usage…`,
  the first line of the holder's summary, its own untrusted words shown through `visible` and cut at 120 characters (`model.ts`
  `checkpointNote`). It changes only when the holder writes one, and it sits below the request cards. With a stalled agent it says where
  the work stopped (`2026-12-06-r5-checkpoint-dark.png`, `2026-12-06-r5-checkpoint-light.png`, a probe with the project on its machine's
  own board, `board.local_review`).
- **The states fixture lost its work in progress.** `scripts/screenshots-office-states.mjs` claimed its tasks as `t-1`, `t-2`, …, and a
  board now numbers its tasks by time (`t-1796567578764000`), so with a current build every claim failed without a word: no task in
  progress, no `Stalled` agent. The fixture now makes its board calls through the board-keeper's mesh relay (`--relay-session`, as
  `scripts/e2e-team.mjs` does) and reads each task's id from the answer; a refused call is printed.
- **Every machine's floor said the project's whole board.** A project on several machines has one board, and the building rail's
  `In progress 2` counted that board on each machine's floor: Studio's `proj` said `In progress 2` for two tasks laptop's board-keeper
  held. A floor now counts the tasks in progress its own agents hold (`OfficeAgent.held`, from the same owner match as a desk tag's
  task; `floorRows`) (`2026-12-06-r5-floor-held-dark.png`, `2026-12-06-r5-floor-held-light.png`). The board wall on a floor still shows
  the project's board, which is one board.
- **Every agent of a shared workspace said its count.** Gap 16 ended each desk tag and Places row in its workspace's changed files, so
  the six agents of the fixture's one folder each read `· 1 file` (and a fleet that works in one folder, as this project's own agents do,
  would say the same number on every desk). It told nothing about any one agent, and it cut what an asking agent wants in Places. An
  agent whose workspace another agent of the floor shares now leaves it out (`model.ts` `sharingWorkspace`), and the floor says it once
  above its agents (`1 file changed in the workspace its agents share`); an agent in a workspace of its own (a worktree) keeps its
  count, and the close-up still says it with Open changes (`2026-12-06-r5-shared-files-light.png`, `2026-12-06-r5-shared-files-dark.png`).
- **Traffic's buttons outweighed its messages.** Each message carried `Show route`, `Visit sender` and `Visit recipient`, which
  wrapped to two rows in the 1440-wide rail, so three messages filled it with buttons. They read `Show route`, `Sender` and
  `Recipient` now and fit one row; each Visit button's label and title name whom it visits (`Visit the sender, acp-chat · mint`), and
  they stay kit buttons (Gap 14) (`2026-12-06-r5-traffic-actions-dark.png`, `2026-12-06-r5-traffic-actions-light.png`).
- **"Just now" named a state, not the work.** A row for an agent that began to work said `Working · just now`, so the feed told who
  moved but not on what; the reader had to visit each agent. A state's row now says what the agent does in it, the line its desk tag
  says (the task it took; a terminal's screen is never read), while that state is still its own: `Working · Fix the login · just now`
  (`model.ts` `stateDoing`). A state it has since left, and a machine not reached, say only the state, as before. A working agent
  with no task says only its state too: the window holds no words of a chat or adapter agent (a tile's `preview`, which `agentDoing`
  would read for one, is filled only in the demo), recorded in `docs/backlog/follow-ups.md`.
  A line that wraps moves its time (`· just now`) to the next line whole. The feed sits below every request card, so the longer line
  moves none of them (T44) (`2026-12-06-r5-just-now-work-dark.png`,
  `2026-12-06-r5-just-now-work-light.png`).
- **A task whose agent ended was nobody's.** Gap 17 left for later the task in progress whose holder no longer runs: the Office skips
  an agent that ended, so its task showed only as `In progress` on the board wall, with no agent at any desk. Campus's "Stalled" now
  lists it too, by the board's own rule (`ownerEnded`: the agent closed, not stopped with its machine): the agent's name, the task,
  where it ran and `ended 12 minutes ago`, with a grey dot (not running; green would read as done well); the row opens that floor
  (`overview.ts`). A task on a shared board is listed once, on the floor of the machine its agent ran on
  (`2026-12-06-r5-stalled-ended-dark.png`, `2026-12-06-r5-stalled-ended-light.png`).
