# The 3D Office at scale: a review end to end (t-6313)

Reviewed: main at 5de71a637. `apps/web/src/office` is unchanged from there to cdd53b406 (`git diff --stat` is empty). This doc is
review only: it changes no product code. Every scale picture comes from the fleet fixture (§1), which is now in the dev server.

Earlier rounds already cover the Office at the demo's size (three machines, at most eight agents):
[the five audit rounds](2026-12-05-office-audit.md) (Gaps 1–20), [the phone audit](2026-12-06-office-phone-audit.md) and
[the visual quality plan](2026-12-10-live-office-visual-quality-plan.md) (t-5506). None of them went past nine agents on a floor, four
floors in a building or twelve machines, which are the limits the scene is built around. This round starts at those limits. Each
finding says whether it is **new**, **still open** from an earlier round, or **partly fixed** (fixed for the demo's size, open past it).

## 1. What was run

- **Fixture:** `?office-fleet=NAME` in the dev server's demo (`fixtures.ts`; an export's throwaway during the review, in the dev
  server only since the harness landed, never in a build) replaces the demo's agents, machines,
  approvals, boards and projects with a generated fleet. Agents are named `<kind> · <colour>`, and their states cycle working, idle,
  working, finished, idle. One agent, renamed **zed · violet**, needs you and has one approval. Its name sorts last, so it lands on the
  last machine's last floor, past every limit.
- **Fleets:**
  - **One machine, one project:** 1, 8, 9, 10, 30 and 100 agents.
  - **One machine, 100 agents in 10 projects (10 floors).**
  - **One machine with 4 and with 5 floors**, 3 agents each.
  - **Several machines,** each with 2 projects × 3 agents: 5 machines (1 offline), 12 (2 offline), 13 (2 offline) and 20 (3 offline).
  - **One project across six machines** ("shared-app"), with each machine's own projects beside it.
- **Browser:** headless Chromium 1248 at 1440×900 and at a 390×844 phone. Desktop is shot in both themes; phone in dark, with the
  key phone cases also in light.
- **What each run records:**
  - the campus, then the machine that holds zed, then its floor;
  - `renderer.info` after the last render: draw calls and triangles;
  - the visible tags, needs-you chips, "+N" and the stage hint;
  - whether zed has a tag, and whether the rail lists zed.
- **Follow-up shots:**
  - how zed is reached from the rail, from the map chip, and from Places → "Needs you (1)";
  - the shared project chosen in "Project across machines".
- **Perf:** draw calls and triangles come from the same runs (§6). Frame timing needs a perf window (planned after v0.3.68) and
  real-GPU runs (asked of mac and WHITE). §6 has them: blackview's perf window, then mac's (2026-12-12); a phone's frame time is
  still pending.

## 2. Limits the scene is built around (code)

| Limit | Where | What happens past it |
| --- | --- | --- |
| 12 buildings on the campus (`CAMPUS_LIMIT`) | `scene.ts:29`, `:305`; tags `Office.tsx:557` | The 13th and later machines are not drawn and have no tag. |
| 4 floors in a building (`FLOOR_LIMIT`) | `scene.ts:309` | A 5th project has no floor until it is chosen in Places. |
| 9 desks on a floor (`DESK_LIMIT`), 3 per floor on the campus | `scene.ts:312`; tags `Office.tsx:299` | The 10th agent has no desk and no tag. |
| Order | `byName` (`model.ts:70`), then `includePlaces` (`directory.ts:42`) | The first N **by name** are kept. Only the selected agent and a traced route's two ends are pinned. |

What gets cut is decided by name, not by what matters. An agent that needs you, a machine that is working, and a floor with a stalled
task all lose their places to a name that sorts earlier.

## 3. Findings: scale and legibility

### O1 — An agent that needs you, past a limit, is not on the map at all (new, high)

**Evidence.**
- **13 machines** ([dark](../ux/screens/office-audit/2026-12-11-t6313-13-machines-campus-dark.png)) **and 20 machines**
  ([light](../ux/screens/office-audit/2026-12-11-t6313-20-machines-campus-light.png)):
  - zed's machine (Maple, then Tundra) is not drawn, and the map has **no needs-you chip** (`needsChips: []`).
  - Two offline machines (Kestrel, Linden) take campus slots that Maple, online with an agent waiting, does not get.
  - The status bar and the right sidebar still say "1 needs you"; the map is the only place that doesn't.
- **10 agents and more on one floor**
  ([30 agents](../ux/screens/office-audit/2026-12-11-t6313-30-agents-floor-dark.png),
  [100 agents](../ux/screens/office-audit/2026-12-11-t6313-100-agents-floor-light.png)): zed has no desk and no tag (`zedTag: 0` from
  one-10 up). With 9 agents it has both.
- **Floors:** by the same code path, a 5th floor holding the only needs-you agent is not drawn (`scene.ts:309` pins only route ends).

**Where.**
- `scene.ts:305`, `:309` and `:312` choose with `includePlaces`, whose `pinned` covers the selection and route ends only.
- `Office.tsx:557` (campus tags) and `Office.tsx:299` (floor tags) take a plain `slice(0, LIMIT)`, so tags and scene can disagree
  as soon as anything is pinned.

**Fix.**
- One function in `directory.ts`, used by both the scene and the tags, picks what is shown. It **pins** what needs you (an agent
  `needs-you`, the floor and machine holding one) as well as the selection and route ends.
- It **ranks** the rest only by online, then offline, and keeps name order within that. A rank by working and idle would move desks
  every few seconds as states flip, so the pinned list carries what matters and the rest stays still.
- The tags read the same list.

**Cost.** About 45 min with `directory.test.ts` cases (a needs-you agent at desk 30, floor 5, machine 13), plus one shot each at
one-30, floors-5 and m13.

### O2 — The campus shows twelve machines with no way to reach the rest from the map, and its hint misleads (new, medium)

**Evidence.**
- At 13 and 20 machines the hint says "Choose a building to see the rest of the campus." Choosing a building shows that building;
  the other 1–8 machines are reachable only through Places
  ([Needs you (1)](../ux/screens/office-audit/2026-12-11-t6313-13-machines-places-needs-dark.png) → zed's row, which does
  [reach Maple › billing › zed](../ux/screens/office-audit/2026-12-11-t6313-13-machines-hidden-agent-dark.png)).
- The same wording problem shows on floors and desks: in a close-up of zed at its own desk, the hint still says "Choose an agent in
  the directory to visit their desk"
  ([close-up](../ux/screens/office-audit/2026-12-11-t6313-30-agents-chip-closeup-light.png)).

**Where.** `Office.tsx:521` (`office-more-buildings`, `-floors`, `-agents`). The hint is chosen by count, not by what is selected.

**Fix.**
- Say what is left out and offer the way there: "8 more machines · Show in Places" (a button that opens Places, filtered to the
  machines not drawn).
- Do the same for floors and desks ("21 more agents on api · Show").
- Drop the hint in an agent's close-up.
- New Fluent strings in en and tr.

**Cost.** About 40 min.

### O3 — On a phone, five or more machines bury the campus under their tags (partly fixed, high on phone)

**Evidence.**
- 5 machines ([dark](../ux/screens/office-audit/2026-12-11-t6313-5-machines-phone-dark.png),
  [light](../ux/screens/office-audit/2026-12-11-t6313-5-machines-phone-light.png)): Atlas, Cedar and Birch are under Ember's tag,
  and the needs-you mark "1" sits on top of them.
- 13 machines ([dark](../ux/screens/office-audit/2026-12-11-t6313-13-machines-phone-dark.png),
  [light](../ux/screens/office-audit/2026-12-11-t6313-13-machines-phone-light.png)): twelve tags in one pile over a 200 px campus;
  no building can be tapped.
- Items 6 and 7 of the phone audit (t-3145) fixed this for the demo's three machines (seven tags, 0 overlapping). Past three it is open.

**Where.** `placeLabels` (`scene.ts:1297–1400`) moves a building tag up past the one it meets, at most 8 steps. On a narrow stage there
is no room left, so tags land on each other.

**Fix.** On a narrow stage, campus tags follow the same rule as a floor's ("Busiest 2"):
- the needs-you building, and the busiest one or two, get a full tag;
- every other building gets a 10 px dot in its state colour at its roof (it stays tappable through the scene's own hit test);
- a "+N machines" chip opens Places;
- the Labels control already names the mode.

**Cost.** About 1 h, with phone-frame e2e and both themes at m5 and m13.

### O4 — A floor's "+N" counts only within its first nine, so 30 and 100 agents both read "+5" (new, medium)

**Evidence.** [30 agents](../ux/screens/office-audit/2026-12-11-t6313-30-agents-floor-dark.png),
[100 agents](../ux/screens/office-audit/2026-12-11-t6313-100-agents-floor-light.png),
[phone, 10 agents](../ux/screens/office-audit/2026-12-11-t6313-10-agents-phone-floor-dark.png):

| Agents on the floor | Tags + "+N" (desktop) | Tags + "+N" (phone) |
| --- | --- | --- |
| 8 | 4 + "+4" | 2 + "+6" |
| 9 | 4 + "+5" | 2 + "+7" |
| 10 | 4 + "+5" | 2 + "+7" |
| 30 | 4 + "+5" | 2 + "+7" |
| 100 | 4 + "+5" | 2 + "+7" |

The title card says "100 agents". The floor says 9.

**Where.** `Office.tsx:299`: `labelAgents = floor.agents.slice(0, DESK_LIMIT)`, and `labelPlan.more` counts within that.

**Fix.** "+N" counts every agent on the floor without a tag. When some have no desk, it says so: "+5 · 21 more in Places" (the second
part is a button, as in O2).

**Cost.** About 20 min.

### O5 — A floor of 10, 30 or 100 agents looks the same, and so does a building of 1 or 100 (new, medium; decided)

**Evidence.** From 9 agents on, the floor draws the same nine desks: one-9 to one-100 are all 50–52 calls and 82k triangles. On the
campus, a building of one agent and one of 100
([100 agents](../ux/screens/office-audit/2026-12-11-t6313-100-agents-campus-dark.png)) are the same model
([30 agents, light](../ux/screens/office-audit/2026-12-11-t6313-30-agents-campus-light.png)). Only the tag's numbers change. Nothing on the map says "this floor is crowded".

**Fix options.**
- **(a) Hot desks:** past nine, a floor gains a compact "hot desk" bench, a row of small instanced figures, one per agent, coloured by
  state. It stays one draw call and scales to 100 at a few hundred triangles each.
- **(b) A counter on the floor's board:** "+21 not at a desk". It is cheap, but it's text, not a picture.
- **(c) Storeys:** a building's height follows its agent count, so 100 agents is visibly a tower on the campus.

I recommend **(a) plus (c)**: the Office's promise is that you see the fleet, and both are picture, not text. (a) needs the perf
window's numbers for 100 instanced figures.

**Cost.** (a) about 1 h. (b) about 20 min. (c) about 45 min.

**Decision (2026-12-12, agent-224).** (a): past nine desks, a floor gains a hot-desk bench of instanced figures, one per agent,
coloured by state, and the "+N" stays as it is now. (c) is not taken: the bench shows a crowded floor, and storeys by agent
count would move buildings under the person as agents come and go. Step 9 builds (a).

**Done in step 9.** Past nine desks, the meeting corner (table, chairs and the iguana's habitat) is a hot-desk bench. It is one to four
long tables with a small crowd figure (body, head and state mark, as in step 8a) on each side, one per agent without a desk. Up to 64
stand 0.3 m apart; past that the pitch and the figures shrink, up to 96. A state change repaints a figure's mark in place. An agent
that needs you, or one you choose, gets a desk, and a click on a figure chooses it. The bench is one walk obstacle, so the cat and the
walks to the door and the board go around it. All the benches in view are one InstancedMesh.

| Floor (real GPU, blackview, the most in 12 frames) | Bench figures | Draw calls before → after | Triangles before → after |
| --- | --- | --- | --- |
| one-9 | 0 | 50 → 50 | 83.0k → 83.0k |
| one-10 | 1 | 50 → 50 | 83.0k → 82.1k |
| one-30 | 21 | 50 → 50 | 83.9k → 84.5k |
| one-100 | 91 | 50 → 50 | 83.9k → 89.7k |

The bench's batch is one call whatever its size, and the iguana leaves with the meeting table, so the count stays at 50.
[30 agents, dark](../ux/screens/office-audit/2026-12-12-t6313-bench-30-dark.png),
[100 agents, light](../ux/screens/office-audit/2026-12-12-t6313-bench-100-light.png).

### O6 — Ten projects on one machine: the building draws four floors and says nothing of the other six (new, medium)

**Evidence.** [10 projects](../ux/screens/office-audit/2026-12-11-t6313-10-projects-building-dark.png):
- The building shows api, auth, billing and cli, and the Places list shows all ten.
- The hint is "Choose a floor to see the rest of this building." No "+6 floors" appears on the building.

**Where.** `scene.ts:309`, `office-more-floors`.

**Fix.** Pin floors as in O1 (the floor holding an agent who needs you). Put a "+6 floors" tag on the roof that opens the floor list (as O2).

**Cost.** Folded into O1 and O2.

### O7 — A project across machines: right in the rail, right on the map (checked, no change)

[Shared project, light](../ux/screens/office-audit/2026-12-11-t6313-shared-project-light.png),
[dark](../ux/screens/office-audit/2026-12-11-t6313-shared-project-dark.png):
- With "shared-app" chosen, the campus draws its six machines with only that project's floors: 98 calls against 168 for all
  projects.
- Each tag counts that project only, and the rail lists "Project locations".
- The needs-you chip of another project leaves the map; the sidebar keeps it. That reads as intended: the map is scoped.

The 12-machine limit applies here too (`Office.tsx:416`, `scene.ts:305`). O1's ranking covers it.

### O8 — Smaller things (new, low)

- **The "Needs you" row on the campus doesn't visit the agent when the right sidebar is open.**
  - `CampusOverview.tsx:144`: `onClick={inSidebar}` focuses the sidebar's card instead. This is deliberate (no second Allow). It is
    the only one-click path to the agent's desk that remains after O1 hides the chip.
  - Once O1 lands, the map chip comes back, and this can stay.
- **The bottom-left "Labels" caption has no backing.**
  - Over a light floor in the dark theme it nearly vanishes
    ([10 projects](../ux/screens/office-audit/2026-12-11-t6313-10-projects-building-dark.png)).
  - Give it the hint's backing token. About 10 min.

## 4. Motion: what moves, and what it means

| State | Motion (`scene.ts:1180–1240`) | Reads as |
| --- | --- | --- |
| working | Typing pose at the desk (`work`, `WORK_LEAN`); walks to the floor's board and back on a task change | Busy. Clear. |
| needs you | Marker bobs, halo breathes and turns; the floor's strips pulse every 1.2 s (`floorPulse.ts`) | Calling. Clear, the loudest motion. |
| idle, no task (on a break) | Walks to the garden by the lift and sits (`garden.ts`) | Resting. Clear, and Gap 8's tag stays at the desk. |
| idle with a task (stalled, Gap 17) | Stays at the desk with the same slow sway as a short idle | Looks like a pause, not a stall. Gap 17 added the tag's words, but the motion is not distinct. |
| finished | Turned 0.65 rad from the desk, still | Hard to read. A still figure is "idle" to most eyes. |
| offline machine | No motion | Correct. |
| **the cat** | Always walks a circuit: the courtyard on the campus, the floor on a floor; naps and watches on a timer (`cat.ts`) | **Nothing.** It is the only motion with no meaning, and it keeps the frame loop running (P1). |

**Proposals.**
- **M1 — The cat's motion means something** (new, low, about 45 min). With nothing to report, it sleeps on its cushion: no
  motion, no frames. When an agent needs you it walks to that desk and sits there, a second cue beside the halo. It sits on the
  floor shown, or in the courtyard nearest that building on the campus. This also removes P1's cost when nothing happens.
  - **Done** in steps 5 and 5b. With nothing to report, the cat dozes at its stop and the loop stops (step 5). When an agent needs
    you, it walks to a spot beside that agent's desk on the floor shown, or to the point of the forecourt nearest that building on
    the campus. It waits there turned to the agent until the agent no longer needs you, then walks back to its round. Under reduced
    motion it is there at once. Counts are under "After step 5b".
- **M2 — Finished reads as done** (new, low, about 30 min). A short stand-and-stretch on the change, then the screen shows the
  green tick, so the desk says it, not the pose.
- **M3 — Stalled gets its own pose** (still open from Gap 17, low, about 30 min). Hands off the keyboard, head down, no sway.
- **M2 and M3 done** in step 11. An agent that finishes stands and stretches once, both arms up and out for 1.6 s, then turns
  from the desk as before. Its screen shows a green tick, and so does the back of its monitor, which the Office's usual views
  face. A stalled agent stands at its desk with its arms down and its head bent 0.28 rad toward the desk, and does not sway.
  Paused or reduced motion skip the stretch. The tick is drawn close up only.
  Stills: [finished, dark](../ux/screens/office-audit/2026-12-12-t6313-finished-tick-dark.png),
  [stalled, light](../ux/screens/office-audit/2026-12-12-t6313-stalled-light.png).

Reduced motion and "Pause motion" stop all of it, and the scene then draws only on change (`scene.ts:1030–1042`). That part is right.

## 5. Navigation and camera

- **N1 — Camera moves are cuts** (still open, t-5506 #4). `reset()` sets the camera at once (`scene.ts:892–935`).
  - A needs-you chip cuts twice, campus → machine → agent, 700 ms apart, which reads as two jumps.
  - OrbitControls has no damping.
  - Fix: a 350 ms ease-out between the two poses (off under reduced motion), and `enableDamping` with 0.12. About 45 min.
  - **Done.** t-6314 brought the ease (`easeCamera`), and step 7 turned damping on. A drag now glides about a second at 60 frames
    a second, then the loop stops again. The probe also found that each frame of the ease started one more frame loop: 13 loops,
    about 780 callbacks a second, for as long as the Office was open. 4a79daf96 (in 0.3.69) asks for one frame at a time.
- **N2 — Keyboard zoom is missing, and keyboard rotate is hidden** (new, low).
  - The canvas takes focus (`tabIndex 0`). Arrows pan, and Shift, Ctrl or ⌘ with the arrows rotate (three 0.187's OrbitControls),
    but nothing says so. There is no zoom key.
  - Fix: +/− and PageUp/PageDown dolly. Name all three in "How to read the office". About 30 min.
  - **Done** in step 10. With the scene focused, + and − or Page Up and Page Down move the camera a quarter nearer or farther, toward
    what it looks at, within the zoom limits. "How to read the office" has a "Camera keys" row, hidden on a touch screen.
- **N3 — Touch** is right: drag orbits, pinch zooms, "Camera views" on a phone. Tags meet 44 px (phone audit). No change.
- **N4 — Walk mode** (WASD, arrows, E, Esc) belongs to agent-216's t-6312 and t-6314. It's out of this round.

## 6. Performance

### What the scene draws (`renderer.info`, last render; headless, so counts are exact and times are not)

| View | Draw calls | Triangles |
| --- | --- | --- |
| Campus, 1 machine, 1 agent | 25 | 85k |
| Campus, 1 machine, 8–100 agents | 29 | 87k |
| Campus, 1 machine, 4 or 5 floors | 58–60 | 122k |
| Floor, 8 agents | 49 | 77k |
| Floor, 9–100 agents | 50–52 | 82–83k |
| Building, 4 floors of 3 agents shown (5 projects) | 60 | 98k |
| Building, 4 floors of 9 desks shown (10 projects, 100 agents) | 145 | 126k |
| Campus, 5 machines | 119 | 303k |
| Campus, 6 machines (all projects / one shared project) | 168 / 98 | 347k / 276k |
| Campus, 12 machines | 281 | 633k |
| Campus, 13 / 20 machines (12 drawn) | 279 / 318 | 632k / 636k |
| Close-up of one agent | 31–35 | 47–70k |

**Reading.**
- Agent count costs nothing in the scene past the desk limit: one-10 and one-100 draw the same.
- Machine count is what costs: about **23 draw calls and 50k triangles per building**, with no batching across buildings. The
  12-machine campus is the heaviest view in the Office, about 10× a single building.
- The shadow pass is counted in these numbers when it runs, and these captures were animating, so it ran in each. Paused, the
  same views draw about 40% fewer calls (table below).

### P1 — The Office keeps drawing about 22 times a second, with its shadows, forever (new, medium; measured)

`scene.ts:1029–1042`: while motion is allowed, the loop draws at 30 fps whenever **any** figure, flight **or the cat** exists. Each of
those draws sets `shadowMap.needsUpdate = true`, re-rendering the sun's 1024² PCF-soft shadow map (512² under 700 px). The campus
always has the courtyard cat. So a campus with one idle agent, or none, draws at 30 fps with shadows for as long as the Office is on
screen. The page being hidden or the Office scrolled away does stop it (`visibilitychange`, `IntersectionObserver`).

**Measured** (blackview's own GPU, see "Measured in the perf window" below): animating, every view draws 22 renders a second, and
every one of them renders the shadow map: 1, 8 and 100 agents, a floor, 5 machines and 12. Paused, the same campus draws nothing.
The loop goes on for **any figure**, not only the cat: an idle agent at its desk keeps it going as much as the cat does. So M1 alone
(the cat sleeps) stops the loop only on a campus with no agents. Step 5 has to stop it when nothing moves, figures included.

**Fix, in order of cost.**
1. M1: the cat sleeps when nothing happens, so the loop stops.
2. Shadows re-render only when a caster moved more than a few centimetres since the last shadow pass. A figure typing in place
   doesn't need a new shadow map every frame; the contact shadows already follow figures.
3. With only small idle motion (typing, sway, the halo), draw at 15 fps, and keep 30 for walking and flights.

**Cost.** About 45 min each. Their before numbers are below. The after numbers are renders and shadow passes per second with the
same fixture: the goal is 0 on a campus where nothing happens, and fewer shadow passes than renders where figures only type.

### P2 — The 12-machine campus has no level of detail (new, medium; done in step 8)

Each campus building draws its floors' furniture, screens and figures at full detail at a distance where a desk is a few pixels.

**Fix.** At campus scale with more than four buildings, a building that is not active draws its slabs, windows lit by state and one
instanced dot per agent. Desks, screens and plants are skipped. A target: under 100 draw calls for 12 machines.

**Cost.** About 1 h, plus the perf window and real-GPU numbers to set the threshold.

**Done (step 8, 2026-12-12).** A breakdown on blackview showed where the calls were: of 174 at 12 machines (paused), about 150 were
the figures, three each (head, body, state mark). The furniture, trees and slabs were already one batch per material, but they held
the triangles: tree crowns alone were 163k. So:
- **8a:** past four buildings with none chosen, every agent is three blocks (body, head, state mark) in one shared batch
  (`crowdDots.ts`). The figures keep their logic (they walk, stand in the garden, can be picked); their own meshes are hidden but for
  the needs-you mark and halo, which still read from afar.
- **8b:** at the same scale, tree crowns use a coarser sphere.

**Threshold and result** (WHITE, RTX 5080 through ANGLE D3D11, Edge 158, the same fixture, all agents working, 10 s; agent-127). On
4a79daf96, the render's CPU time p50 / p95 / max, draw calls and triangles stepped up past four machines:

| Machines | Before | After 8a + 8b |
| --- | --- | --- |
| 1 | 0.4 / 0.7 / 1.1 ms, 29 calls, 87k | (full figures) |
| 4 | 0.6 / 0.9 / 1.3 ms, 93 calls, 240k | (full figures) |
| 5 | 0.8 / 1.7 / 2.2 ms, 117 calls, 302k | 0.5 / 1.1 / 1.4 ms, 31 calls, 178k |
| 8 | 1.0 / 1.7 / 2.2 ms, 201 calls, 447k | 0.6 / 1.2 / 1.8 ms, 37 calls, 264k |
| 12 | 1.6 / **3.6** / 4.6 ms, 279 calls, 632k | 0.6 / **1.4** / 1.7 ms, **45** calls, 375k |

Paused, after: 18, 21 and 25 calls at 5, 8 and 12 machines. No long tasks in any window. The target, under 100 calls at 12
machines, is met.

On blackview's own GPU (AMD Radeon through ANGLE gl-egl, all agents working, 10 s settle then 8 s, steps 5 to 7 underneath), the
render's CPU p50 / p95 and calls without / with the shadow pass: 5 machines 1.3 / 2.2 ms, 73 / 117 → 0.8 / 1.2 ms, 18 / 31; 8
machines 2.0 / 4.5 ms, 124 / 201 → 0.9 / 1.3 ms, 21 / 37; 12 machines 2.9 / 6.2 ms, 172 / 279 → 1.1 / 2.0 ms, 25 / 45. Close to a
building the agents read as small blocks in their own colours, the needs-you agent keeps its halo and mark
([dark](../ux/screens/office-audit/2026-12-12-t6313-campus-detail-dark.png),
[light](../ux/screens/office-audit/2026-12-12-t6313-campus-detail-light.png)); choosing a building draws its figures in full.

### P3 — The phone and the hidden window

- **Phone:** the same scene at `setPixelRatio(min(devicePixelRatio, 1.5))` with a 512² shadow map. P1 and P2 matter most there.
  Pending: a real phone or mac Safari frame time at 5 and 12 machines.
- **Hidden:** the loop stops, measured: 0 renders and 0 rAF with the tab hidden, the Office off screen, paused, under reduced
  motion and with the Office left (table below).

### Measured in the perf window (2026-12-12)

**How.** On 6b5084ed0 with the fleet fixture, in the Vite dev window. Headless Chromium drew through ANGLE on blackview's
own GPU (AMD Radeon, Renoir: `--use-angle=gl-egl --ignore-gpu-blocklist`). The default SwiftShader drew only 3 frames a second,
which says nothing about the loop. The window was 1440 × 900, dark, and each window measured 10 s:
- **renders:** `renderer.render` calls;
- **shadow passes:** renders with the shadow map due;
- **rAF:** every animation-frame callback of the page;
- **render time:** the CPU time of `renderer.render`.
Load average was 8 to 10 from two cargo gates, so times are an upper bound; the counts don't depend on load.

| View | Renders/s | Shadow passes/s | rAF/s | Draw calls (paused) | Triangles (paused) | Render p50 / p95 / max |
| --- | --- | --- | --- | --- | --- | --- |
| Campus, 1 machine, 1 agent | 22.2 | 22.2 | 60 | 25 (16) | 85k (44k) | 0.6 / 1.1 / 2.0 ms |
| Campus, 1 machine, 8 agents | 22.2 | 22.2 | 60 | 31 (20) | 88k (45k) | 0.6 / 0.8 / 0.9 ms |
| Campus, 1 machine, 100 agents | 22.3 | 22.3 | 60 | 33 (21) | 88k (45k) | 0.5 / 0.7 / 0.9 ms |
| Floor, 8 agents | 22.5 | 22.5 | 60 | 49 | 77k | 0.5 / 0.8 / 0.9 ms |
| Floor, 100 agents (9 desks) | 21.6 | 21.6 | 53 | 54 | 83k | 0.7 / 0.9 / 1.1 ms |
| Campus, 5 machines | 22.6 | 22.6 | 60 | 119 (75) | 303k (155k) | 1.1 / 1.6 / 2.8 ms |
| Campus, 12 machines | 19.8 | 19.8 | **41** | 281 (174) | 633k (324k) | 3.2 / **6.5** / 9.4 ms |

In each scenario, the cases that should draw nothing drew nothing: 0 renders and 0 rAF a second, paused, under reduced motion, with
the tab hidden, with the Office moved off screen, and with the Office left for Home (its canvas is gone).

**Reading.**
- The loop draws about 22 times a second, not 30. The 30 fps gate (`now − lastFrame ≥ 33.3 ms`) on a 60 Hz rAF often waits a
  third frame.
- **The shadow pass is about 40% of the draw calls and half the triangles of every render.** The paused render skips it: 174
  against 281 calls at 12 machines. That reading said step 6 (shadows only on real movement) was the cheapest large win. It was
  not: step 6 alone changed nothing, because something on the campus moved in every frame. Idle agents on a break walked their
  garden loop for good, and the cat walked its circuit. Step 5 had to come first (below).
- At 12 machines the page's own rAF falls from 60 to 41 a second, so the window's other work loses frames while the Office is on
  screen. Step 8 (campus level of detail) is what brings the 281 calls down.
- Agent count still costs nothing past the desk limit.

### After steps 5 and 6 (2026-12-12)

**What moved.** With step 6 alone on 6b5084ed0, shadow passes stayed at about 22 a second. A per-frame count found movement in every
frame: idle agents on a break walked their garden loop without end, and with every agent working, the cat's walk alone kept about 13
shadow passes a second going. So step
5 came first, and step 6 went on top of it:
- **Step 5:** an agent on a break walks out to a free spot on its garden loop and stands there. The first to arrive takes the
  farthest spot, so nobody walks through someone standing. When nothing moves, the cat stops at its next stop and dozes. The frame
  loop runs only while something moves, a flight is in the air or the cat is awake. A figure's walking bob is not movement.
- **Step 6:** the shadow map is drawn again only when a figure, the cat or a lift cabin moved more than 3 cm or turned more than
  0.05 rad since the last shadow pass, when a flight is visible, or once a second.

**Counts.** The same fixture, script, window and GPU as above, on 30 s of settling and then a 10 s window. The office code was
6b5084ed0's, before t-6314 (time of day, Tour) landed; the clips below ran on f69336589 with both steps. The fixture forces every
agent's state (`office-state`). With it set, no agent needs you and there is no approval. "Mixed" is the fixture's usual states,
with one agent that needs you. Load average was 12 to 13 from cargo gates: the render rate and the rAF drop under it (12 machines), the share of renders with a
shadow pass and the zeros do not.

| View | Main: renders / shadow passes per s | Step 5 | Steps 5 + 6 |
| --- | --- | --- | --- |
| Campus, 1 machine, 1 agent, mixed | 22.6 / 22.6 | 22.5 / 22.5 | 22.6 / 16.5 |
| Campus, 1 machine, 8 agents, mixed | 22.6 / 22.6 | 22.1 / 22.1 | 22.1 / 16.6 |
| Campus, 5 machines, mixed | 22.6 / 22.6 | 22.0 / 22.0 | 22.8 / 16.0 |
| Campus, 12 machines, mixed | 22.5 / 22.5 | 21.7 / 21.7 | 21.8 / 16.6 |
| Campus, 1 machine, 8 agents, all idle | 22.3 / 22.3 | **0 / 0** | **0 / 0** |
| Campus, 1 machine, 8 agents, all working | 22.2 / 22.2 | 21.9 / 21.9 | 22.0 / 16.3 |
| Campus, 12 machines, all idle | 22.3 / 22.3 | **0 / 0** | **0 / 0** |
| Campus, 12 machines, all working | 22.2 / 22.2 | 19.7 / 19.7 | 20.4 / 16.2 |
| Floor, 8 agents, all idle | 22.1 / 22.1 | **0 / 0** | **0 / 0** |
| Floor, 8 agents, all working | 22.4 / 22.4 | 20.8 / 20.8 | 22.1 / 11.2 |

**Reading.**
- **A quiet Office now draws nothing.** On a campus or floor where every agent is idle, the loop stops once the agents have walked
  out and the cat is asleep, about 15 s after the Office opens. A probe at 12 machines found every resting agent at its spot when
  the loop stopped. An agent counts as on its way by where it is on its trip, so a lift ride or a wait for the lift keeps the loop
  going. It was 22 renders and 22 shadow passes a second, for good. The rAF
  went from 60 a second to 0.
- **Where agents work, the loop still runs.** Typing figures, the needs-you halo and a walking cat move. That is wanted.
- **Step 6 saves about a quarter of the shadow passes there, not most of them.** The cat walks 0.69 m/s, about 3 cm a frame at 22
  frames a second, just over the 3 cm mark. A floor clip with every agent working, both themes, is with the clips. So while it walks, almost every frame is due. Most of the passes left are the cat's.
  On a floor, where it pauses more, half of the passes are gone. Typing figures don't move their roots, and they no longer cause
  any pass.
- **Clips and shots:** the quiet office settling, both themes, with the renders per 5 s: dark 109, 93, 1, 0, 0, 3, 0, 0; light
  113, 94, 1, 0, 0, 3, 0, 0. The few after the stop are single frames every 15 s from the window's own updates (the scene's
  `update` asks for one draw); the loop does not start again. Stills:
  [dark](../ux/screens/office-audit/2026-12-12-t6313-quiet-office-dark.png),
  [light](../ux/screens/office-audit/2026-12-12-t6313-quiet-office-light.png). The clips (webm, 5 to 6 MB) stay out of the repository.
- **What is left for the cat.** Its shadow could be a contact shadow, like the figures' feet, so that its walk no longer needs the
  shadow map. t-6425 did that; the counts are under "The cat's contact shadow" below.

### After step 5b (2026-12-12)

The same fixture and GPU, on 016f6fb3f and with step 5b, fleet one-8 with its usual states (one agent needs you), 20 s of settling
and then a 10 s window. Before 5b the cat walked its round while the agent waited; now it waits beside the agent.

| View | 016f6fb3f: renders / shadow passes per s | Step 5b |
| --- | --- | --- |
| Campus, dark | 22.7 / 13.5 | 22.5 / **1.0** |
| Campus, light | 22.9 / 13.1 | 22.6 / **1.0** |
| Floor of the agent who needs you, dark | 21.9 / 17.2 | 22.4 / **1.0** |
| Floor of the agent who needs you, light | 22.1 / 16.4 | 22.3 / **1.0** |

**Reading.**
- The loop still runs, for the halo and the marker; that is wanted.
- With the cat seated, nothing casts a moving shadow, so only step 6's once-a-second pass is left.
- On the floor the cat waits 1.02 m from the agent, beside its desk: far enough that the crowd never nudges either of them.
  Stills: [dark](../ux/screens/office-audit/2026-12-12-t6313-cat-waits-dark.png),
  [light](../ux/screens/office-audit/2026-12-12-t6313-cat-waits-light.png).
- On the campus it waits at the point of the forecourt nearest the building. The forecourt's walkable strip is in front of the
  pavilion, so on the campus it reads as a small cue at best; the halo and the tag carry the message there.

### The cat's contact shadow (t-6425, 2026-12-12)

The cat no longer casts a shadow-map shadow. It keeps the soft shadow it already had under it, now 1.0 × 1.3 and laid 7 cm along +x and
6 cm along −z from its body whichever way it faces, so it still shows beside the body, away from the day sun, as the figures' do. Its walk
is no longer a shadow caster that moves (`castersMoved`), so a walking cat no longer makes the shadow map due.

**Counts.** `scripts/perf-office-matrix.mjs`, blackview's GPU (gl-egl), day, 20 s of settling and then a 10 s window. The base is
4cb066e25's office code. Load average was 11 to 22 from cargo gates. The base's light floor row is from a second run: the first
clicked before the building's tag showed and measured the campus, and the script now waits for the tag.

| View, fleet one-8 | Base: renders / shadow passes per s | t-6425 |
| --- | --- | --- |
| Campus, mixed, dark | 22.5 / 1.0 | 22.3 / 0.9 |
| Campus, mixed, light | 22.2 / 1.0 | 22.7 / 1.0 |
| Floor, mixed, dark | 22.4 / 0.9 | 22.2 / 0.9 |
| Floor, mixed, light | 21.0 / 0.9 | 22.9 / 0.9 |
| Campus, all working, dark | 22.3 / 14.1 | 22.1 / **1.0** |
| Campus, all working, light | 21.9 / 13.9 | 21.8 / **1.0** |
| Floor, all working, dark | 20.1 / 17.8 | 22.1 / **0.9** |
| Floor, all working, light | 21.6 / 17.2 | 22.1 / **0.9** |

**Reading.**
- Where agents work, the shadow passes go from 14 to 18 a second down to step 6's once a second. The loop still runs for the typing
  figures and the cat, which is wanted. Mixed was already at one pass a second, because there the cat sits beside the agent who
  needs you (step 5b).
- Stills, before and after, close up on the floor of the agent who needs you: [dark](../ux/screens/office-audit/2026-12-12-t6425-cat-shadow-dark.png),
  [light](../ux/screens/office-audit/2026-12-12-t6425-cat-shadow-light.png). Before, the shadow map laid a long soft shadow on the
  mat to the cat's right. Now a short one lies there. The paws still read as standing on the floor.

### Pending numbers (marked in the plan)

| Measurement | Where | Status |
| --- | --- | --- |
| Renders, shadow passes and rAF per 10 s: animating, paused, reduced, Office off screen, tab hidden, Office left; at 1 machine with 1, 8 and 100 agents, and at 5 and 12 machines | blackview perf window, real GPU | **done**: table above |
| Same counts before and after steps 5, 6 and 8 | blackview, the same fixture and script | **done**: 5 and 6 above; 8 on WHITE (P2) |
| Same on a real GPU elsewhere | mac (agent-71), WHITE (agent-127) | **mac done** (below); WHITE's P2 numbers are in step 8 |
| Frame time on a phone at 5 and 12 machines | a real phone or mac Safari | pending |

**The harness.** `scripts/perf-office-matrix.mjs` repeats these counts on any machine: a scenario is `fleet[+state][+floor]`, run
against `npx vite` in `apps/web`, with the theme, the viewport (or a phone), the ANGLE back end and the Chromium taken from the
environment (its header). It prints renders, shadow passes and rAF per second, the render time and the GPU the page got. On
96cad3d63 here it gave back step 5b's row: one-8 campus 22.3 / 1.0 dark and 22.4 / 1.0 light, its floor 22.0 / 0.9 and 22.2 / 0.9.

### On a mac's GPU (agent-71, 2026-12-12)

The harness on 0dc8b9fbc (with t-6425), on an Apple M4 through ANGLE Metal, headless Chrome 158, 1440 × 900 at scale 1, day, every
agent working, 25 s of settling and then a 10 s window, one context per case and theme. Every window was hooked and drew on the
GPU. Load average was 1.5 to 2.9, with no cargo running. "Paused" clicks Pause motion first (a local addition to the script).

| Campus, all working | Theme | Renders / shadow passes / rAF per s | Render p50 / p95 / max (ms) | Calls, triangles (last render) |
| --- | --- | --- | --- | --- |
| 5 machines | dark | 22.1 / 1.0 / 60 | 0.8 / 1.0 / 1.3 | 18, 92k |
| 5 machines | light | 22.3 / 1.0 / 60 | 0.6 / 0.7 / 1.0 | 18, 92k |
| 8 machines | dark | 22.0 / 1.0 / 60 | 0.4 / 0.7 / 0.9 | 21, 137k |
| 8 machines | light | 22.2 / 1.0 / 60 | 0.6 / 0.9 / 1.1 | 21, 137k |
| 12 machines | dark | 22.2 / 1.0 / 60 | 0.4 / 0.7 / 0.9 | 25, 195k |
| 12 machines | light | 22.3 / 1.0 / 60 | 0.4 / 1.0 / 1.3 | 25, 195k |
| 5, 8, 12 machines, paused | both | 0.2 / 0 / 0.2 | 0.3 to 0.7 (two renders) | as animating |

**Reading.**
- The loop runs at the same 22 renders a second as on blackview. The shadow map is drawn once a second at every size, and the page
  keeps its full 60 rAF a second even at 12 machines, where blackview's AMD lost frames before step 8. Paused draws only the window's
  own updates.
- The render's CPU time stays near or under 1 ms at the 95th percentile at all sizes. The GPU's own frame time is not measured.
- Calls and triangles are those of the last render, which had no shadow pass, so they are lower than counts taken on a render
  with one.
- Chrome logged that three.js falls back from `PCFSoftShadowMap` to `PCFShadowMap` (0.187). The scene asked for the soft one
  (`scene.ts`), so what was drawn was already the plain PCF map. t-6510 asks for `PCFShadowMap`, and the stills show no change.

## 7. Plan, ranked (each step one push, under 1 h)

| # | Step | Findings | Files | Needs perf numbers |
| --- | --- | --- | --- | --- |
| 1 | Show what matters past the limits: pin needs-you agents, floors and machines; offline machines last; tags and scene read one list | O1, O6 | `directory.ts`, `scene.ts:305–312`, `Office.tsx:299,557`, tests | **done**: d156f3e36 |
| 2 | Say what is left out, with a way there: "8 more machines · Show in Places", "+6 floors", no hint in a close-up | O2, O6 | `Office.tsx:521`, `web.ftl` en/tr | **done**: 14c9019a7 |
| 3 | "+N" counts the whole floor ("+5 · 21 more in Places") | O4 | `Office.tsx:299`, `scene.ts` placeLabels | **done**: 43c2b1495 |
| 4 | Phone campus with five or more machines: full tags for needs-you and the busiest two, state dots for the rest, "+N machines" | O3 | `Office.tsx`, `scene.ts` placeLabels, `office.css` | **done**: 0a829786e |
| 5 | The loop stops when nothing moves (idle figures hold still, the cat sleeps) | M1, P1 (1) | `cat.ts`, `garden.ts`, `scene.ts` tick | **done**: counts above |
| 5b | The cat goes to the agent who needs you | M1 | `cat.ts`, `scene.ts` | **done**: counts above |
| 6 | Shadows re-render only on real movement | P1 (2) | `shadowPass.ts`, `scene.ts` tick | **done**: counts above |
| 7 | Camera eases between poses, damping on | N1 | `scene.ts` reset | **done**: the ease came with t-6314; damping and one frame loop |
| 8 | Campus level of detail past four buildings | P2 | `crowdDots.ts`, `scene.ts`, `scenery.ts` | **done**: WHITE numbers in P2 |
| 9 | A crowded floor looks crowded: hot-desk bench (and storeys by agent count) | O5 | `scene.ts`, `floorPlan.ts`, `campus.ts` | **done**: (a), the bench, 0160d27e7; still 50 calls at 100 |
| 10 | Keyboard zoom, and the camera keys named in the legend | N2 | `scene.ts`, `Office.tsx`, `web.ftl` | **done**: N2 |
| 11 | Finished and stalled poses | M2, M3 | `scene.ts`, `avatarMotion.ts` | **done**: M2, M3 |
| 12 | "Labels" caption backing | O8 | `office.css` | **done**: ff5d61550, 8cb34b12d |

**Status (2026-12-12): every step is on main.** Steps 5 to 11: 5 749c13a46, 5b b8c12dcad, 6 1bf572dae, 7 251f7284a,
8a 2918a5faf, 8b 016f6fb3f, 9 0160d27e7, 10 6d1142dcf, 11 7e5240203. Left, in [follow-ups](../backlog/follow-ups.md): a phone's
frame time. The cat's contact shadow is done (t-6425), and so are the mac numbers (above). O5 (c) is decided: not taken.

Steps 1 to 4 make the Office tell the truth at scale and need no numbers: they come first. Steps 5, 6 and 8 wait for the perf window,
and 9 waits for 8.

The order with agent-216's work in `apps/web/src/office` is agreed:
1. t-6312, the walk and pose fix, lands first. It touches `avatar.ts`, not `scene.ts`. Its `perf-office` numbers are p95 2.20 ms at
   30 agents and 2.00 ms at 100, with no frame over 8 ms.
2. Steps 1 to 4 come next.
3. t-6314 (time of day, Tour) goes on top.

Steps 5, 6, 7 and 11 change `scene.ts`'s tick and pose code, which t-6314 may touch too, so they are leased with agent-216.

## 8. Files

- Screens: `docs/ux/screens/office-audit/2026-12-11-t6313-*.png` (17).
- The fixture (`fixtures.ts`) and the renderer probe (`scene.ts`, `window.__officeRenderer`) are in the dev server only, for
  `scripts/perf-office-matrix.mjs`. The shot scripts stay in the export.
