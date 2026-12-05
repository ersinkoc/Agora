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
