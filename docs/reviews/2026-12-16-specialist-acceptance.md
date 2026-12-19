# Project specialists before activation

Step 13 of [ADR-0185](../adr/0185-specialist-roles.md).
Acceptance plan for t-9195, t-9493, t-9475 and t-9321. Pinned-flow checks require an activation candidate.
Use a disposable local owner window, a second owner window for concurrent edits, a viewer,
and test agents on the same board. Use no personal accounts, work or briefs.

## Run the picker check

Use the [browser harness](../../scripts/browser-harness.mjs) prerequisites with a production web
build, local binaries and Chromium. Run this only on an activation candidate offering
`team.specialists.v1`. The environment switch below enables the test only. It never grants
capabilities or modifies the application. For flow checks the hub and the selected board writer
must also offer `flow.specialists.v1`, with flow support and owner signing available.

```sh
AGORA_E2E_SPECIALISTS=1 AGORA_SCREENSHOTS="$PWD/target/specialist-shots" \
  node scripts/e2e-specialist-picker.mjs
```

With the switch unset, expect SKIP. With it set, require eight successful combinations and
eight picker images. A missing entry point or capability blocks acceptance. The script starts
a local shell in a scratch project, opens an unsaved draft and selects icons. It never saves,
assigns or starts a flow. Check the rest by hand. Record the commit, browser, viewport, language,
theme, screenshot path and result for each case. Retain the failing step and actual output.

| Window | English light | English dark | Turkish light | Turkish dark |
| --- | --- | --- | --- | --- |
| 1280 × 900 keyboard | Pending | Pending | Pending | Pending |
| 390 × 844 touch and keyboard | Pending | Pending | Pending | Pending |

## Reach the editor and choose a badge

1. From Agents, use Tab to reach Board (Pano), Enter, then choose the project and Team (Ekip).
   On a phone start at the bottom Board tab. Require a discoverable path to Team at that width.
   The current phone board shows a flow action but no dedicated Team row. Check this path before
   activation. Resizing a desktop editor after opening it does not exercise phone navigation.
2. In Project specialists, Tab to New specialist (Yeni uzmanlık) and press Enter. Locate Name,
   Role, Badge (Rozet), instructions, Cancel and Save in that order. The role list excludes Leader.
   Empty or whitespace-only required fields leave Save unavailable.
3. Starting on Role, Tab through all twelve choices. Each needs a visible focus ring distinct from
   its selected state. Use Space and Enter alternately. Exactly one choice stays pressed, the draft
   stays open and no submit occurs. Shift+Tab goes back in reverse order. A screen reader must
   announce the translated shape, button role and pressed state. Check code, check mark, board,
   chat, stack, palette, search, branch, pencil, gauge, flow and files against the actual symbols.
   Numbered names such as “Badge 1” or “Rozet 1” fail even when unique.
4. At 390 px, tap every choice. Require at least 44 × 44 CSS px for each hit area with no overlap,
   clipped focus, sideways page scroll or hidden last row. Inspect both themes for legibility
   (4.5:1 text, 3:1 control indicators). Compare all screenshots. The static finding t-9475
   identified numbered labels and a 34 px default button. Keep this check open until verified.
5. Tab to instructions and back. Cancel discards the unsaved draft. For each modal opened below,
   check initial focus, Tab and Shift+Tab containment, Escape cancellation while idle and return
   to the opener. An inline form has its own Cancel button.

## Check the role, assignment and flow by hand

- Enter a new name, badge and instructions. Refresh the same team from the other owner window
  before saving. Keep the unsent draft and save once against the new version. Switching writer
  or project must clear it. Reload and verify the saved name, badge, base role and instructions.
- Create a second specialty with the same base role. Try a duplicate name, blank instructions
  and more than 8192 UTF-8 bytes. Expect a refusal or disabled Save and no extra entry.
  Verify the viewer cannot edit or assign roles. On a hub without the capability no editor appears.
- Assign a specialty to a running agent with the matching base role. An offline agent or another
  base role is ineligible. Check the displayed agent and machine, then remove and restore the
  assignment. No assignment writes a brief into a terminal or adds permissions.
- In [flow setup](../ux/flows.md), select the badge and inspect the chosen agent, role and complete
  instructions before confirming. Try the agent-only choice and Cancel. Neither may silently
  enable a specialty. Check that the independent reviewer cannot be the worker. On an unsupported
  writer the badge must not promise a pinned role.
- In separate runs, restart the agent, change the assignment and edit or delete the selected role.
  Cancel an edit first and check it leaves the assignment intact. A confirmed change must not let
  an old review continue with another run or revision. Reconnect, check the affected part and
  current mismatch, then select and review again. Do not infer the original pause reason or show
  internal identifiers when a tile is absent.

### Two-window draft check (t-9321)

On 2026-12-18, the production web build at `007f2ce3f` ran against a disposable
local hub and nodes (Agora 0.3.85 debug build and fake agents). The two owner windows
signed in separately in Chrome 158.0.8127.89 on arm64 macOS 27.2.1, at 1280 × 900 in
English. The test used the published `team.specialists.v1` catalogue.

| Scenario | Light | Dark |
| --- | --- | --- |
| The other owner window added an unrelated role, advancing the team from version 1 to 2 while the new specialist's name, badge and instructions stayed in the open form | Pass | Pass |
| One Save created exactly one catalogue row and advanced the team to version 3 in both windows. Reloading and reopening the role confirmed its name, badge, base role and instructions | Pass | Pass |
| Changing projects and returning cleared the unsaved draft | Pass | Pass |
| Adding a second machine to a separate disposable project with Review enabled moved its board from the machine to the hub. The new writer's editor opened without the machine writer's unsaved draft | Pass | Pass |

The Mac run captured the retained draft, the saved role, the project switch and both sides
of the writer switch in each theme. The picker matrix and pinned-flow cases have their own acceptance runs.

## Shared board with a pinned Developer (t-10342)

Run the shared flow check on a disposable activation candidate with the same prerequisites
as the picker check. Leave `AGORA_REMOTE_ORIGIN` unset. The switch chooses the test case only.

```sh
AGORA_E2E_SPECIALISTS=1 node scripts/e2e-flow-shared.mjs
```

The owner creates a Developer specialty, assigns it to the only eligible running agent,
turns on Review, chooses the badge and checks the instructions before signing. Require
the work on lap, its check there, a separate reviewer on desk, acceptance and Stop.
Run again without the switch to cover the ordinary flow.

On 2026-12-18 two private Linux builds from `20aa9fed7` used the same production web
build, Chromium, a loopback hub, two project nodes and fake agents. Both candidates enabled
the node and hub specialist flow writers, offered `FLOW_SPECIALISTS_V1` on the team writer
nodes, included it in `HUB_CAPABILITIES` and advertised it in the unscoped owner's Welcome.

- Without the word in the hub's `projection::PUBLISHED_CAPABILITIES`, the badge and brief
  appeared, but confirming showed “This board does not take flows.” The window checks the
  pinned machine's capabilities in `flowLive.ts` before signing. It never sent the enable.
- Adding only that entry let the signed enable succeed. The worker on lap claimed the
  task and reported. The check passed and a different agent on desk took the review.
  The owner accepted the task and stopped the flow.

At activation, move `flow.specialists.v1` out of `NOT_OFFERED_YET` in
`publishedCapabilities.test.ts` together with the projection change. Keep the machine
capability check in place. These runs cover the shared flow with fakes. The real-machine
checks below remain outstanding.

## Synthetic checks before the owner walk (t-9195)

On 2026-12-18 the Linux candidate above passed two additional Chromium runs. Both used
the fake adapter and disposable Git projects. The counts include setup and UI checks.
To repeat the probes in a private copy, use the candidate with the projection entry and
the opt-in scenario from `dbb15b112`.

| Probe | Result |
| --- | --- |
| Apply the same Team setup, Developer badge selection and confirmation check to `scripts/e2e-flow.mjs` on desk's own board | 34/34. The Developer claimed the task. The passing check led to a different reviewer and owner acceptance. A failed check on the next task paused it without creating a review. Stopping that task let the flow take a third task. |
| In the specialist run of `scripts/e2e-flow-shared.mjs`, call `await stack.stopHub()` and `stack.startHub()` after the Developer claims the task and before reporting. Wait for the shared board to return and reopen Flow. | 25/25. The task still belonged to the Developer on lap and the flow was enabled. The report led to a passing check, review on desk and owner acceptance. |

On unmodified `20aa9fed7`, the library test filters `pinned` and `specialist` matched
10 hub tests and 23 node tests, all passing. The matches include unrelated uses of pins.
The relevant tests cover signature domains, a stale assignment while waiting, ending a
running check on the node when its pins expire, and refusing a carried give for another run.

The browser probes observed claims and subsequent steps. They did not compare the run
in a live agent's delivery log, interrupt a claim in flight, restart the node, or inspect
the restored signed pins. All six real-machine checks below remain open.

## Restarts with fake agents on two nodes (t-9195, 2026-12-19)

`AGORA_E2E_SPECIALISTS=1 AGORA_E2E_SPECIALIST_RESTARTS=1 node scripts/e2e-flow-shared.mjs` on a private activation candidate of
`3a1140ba3` (blackview, Linux, debug build, Chromium, a loopback hub, nodes `desk` and `lap`, fake adapters only). The candidate turns on
`SPECIALISTS_ENABLED` in the hub and the node and offers `flow.specialists.v1` from the team-writer nodes, in `HUB_CAPABILITIES`, the
unscoped owner's `Welcome` and `projection::PUBLISHED_CAPABILITIES`; nothing of it is on main. 37 of 37 checks in each of three runs; the
same script without the restart switch passes too.

After task 1's ordinary pass, task 2 is given to the pinned Developer D on lap, which claims it. Then:
- **D's run ends and its node starts it again** (its adapter killed; a new run). The card says "The flow is paused" and the Developer
  "Not running"; D's report from its new run is refused (`task.not_owner`); 15 s later no check has run and no review task exists.
- **lap's node and the hub restart** with that run paused: the card reads back "The flow is paused", the task waits with no holder
  ("Give to an agent"), and still no review task.
- **Going on.** D is resumed by hand (a node's restart ends an adapter agent it does not hold). Its new run keeps the Developer role,
  `not_bound` (ADR-0155 point 1: a new run has no binding until the owner binds it); the owner binds it (`agora team role`), assigns the
  specialty to it in the Team panel and enables the flow again with fresh signed pins. The task is given to D's new run, D reports, the
  check passes on lap and R gets the review on desk.

What this covers of the list below, with fakes: item 4 at its "waiting for the report" step on the hub's board (the pinned run gone
rather than the assignment edited) including "enabling again goes on", and item 5's "read back paused after a node and a hub restart".
Still open: item 3 (the fake adapter claims at once, so there is no gap between the give and the claim to restart in), item 4 at "a
give in flight" and on a machine's own board, item 5's "the pins are those the owner signed" and "an unrelated
team edit does not make them stale", and items 1, 2 and 6, which need real agents. Two things the owner meets on the way, for t-9208's
owner-window reasons: after a pinned run changes, the role shows unbound and the specialty assignment is gone, and only binding the role
again (the test does it from the CLI) brings the Team panel's assignment back.

**Item 4 at "a check running" (t-10412, 2026-12-19).** The same script and switches on a private activation candidate of
`d0821d00b` (ADR-0191 complete: c64d335d4), blackview: after task 2 is accepted, task 3 is given to D, D reports, and its check, a
script in lap's clone that marks its start and waits 30 s while the clone holds `slow`, starts on lap. The owner clears the Developer's
specialty in the Team panel while it runs: task 3's run pauses (its pins went stale), the hub ends the check on lap with
`FlowCheckEnd` (its log: "a check no run waits on was ended on lap"), the check never returns (35 s later no return marker), and no
review task is made. Green in two runs; red with the hub's sweep turned off (never pushed): the check returns and the hub logs no end.
The fake-agent part of t-10412 is therefore met; the same on a machine's own board is ADR-0185 step 10's own test
(`a_pinned_runs_running_check_is_ended_when_its_pins_go_stale`, 00999d31b).

## Pinned runs on two real machines (t-9195)

Owner walk of the engine, not of the picker. Needs a hub and two machines on an activation candidate
that offers `team.specialists.v1` and `flow.specialists.v1`, a pinned flow with a `take`, `give`,
`wait` (for the report), `check` and `branch`, and real agents (not the fake agent) pinned by
specialist revision and run. The unit tests prove each part against fakes; these checks are what
they could not reach. Record the commit, machines and the node and hub log lines for each case.

1. **Own board, real claim.** On a machine whose own board runs the flow, a pinned give reaches the
   real agent, the agent's claim goes through the driver and the card is claimed in the board's own
   commit. The test harness cannot show this: its board project is a literal while a real agent's
   project is repo-derived.
2. **Hub-carried, real claim and typing.** The same flow on a shared board: the hub's give is
   typed into the real agent's terminal (or submitted to its adapter) only while its run is the
   pinned run. Check the `run` of the give against the agent's run in the log.
3. **A restart during a waiting claim.** Restart the pinned agent after the give and before its
   claim. The give must not start on the new run, and the run waits for the owner (read the log,
   change nothing by hand).
4. **Stale pins at every step.** For each of: waiting for the report, a check running, a give in
   flight: edit or clear the assignment, then restart the agent. The run pauses (refused) on the
   node's own board and on the hub's, a running check ends, no card moves, and enabling the flow
   again with fresh signed pins goes on. The owner window shows no reason today (follow-up t-9208).
5. **Restored records.** Restart the node and the hub with a pinned flow in force and a run paused
   or waiting: the record is read back whole, the pins are those the owner signed, and an
   unrelated team edit does not make them stale.
6. **Untested line.** The `run:` of a hub-carried give (`hub_flow_give.rs`) has no end-to-end test
   other than item 2: confirm it there.
