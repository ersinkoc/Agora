# Machines: what today has, and where the new page puts it

The check list of slice 7 (`plan.md`), read by agent-12. No code before the maintainer has chosen the look.

## Decided (agent-305, 2026-12-26)

By the numbers of the list below. Where a later row says something else, this holds. The pictures `machines`, `machjobs`, `machupdates`,
`machine` and `machineoff` were made or mended after it.

1. Jobs get a real page: running, waiting, ended, Cancel with its question, Output, the job's agent.
2. The Updates tab keeps both kinds apart, "Agora on your machines" and "The agent programs", each with its own check, scope and warnings.
3. Old machines keep their folded section with Forget and Clean up. An offline machine's page can forget it.
4. Join requests and the window for a new machine keep the trust choice and both presses.
5. On the phone a tap opens the machine's own page, as today, not a row inside the list. All addresses stay.
6. All agents are one press below the three that use the most, with today's sorting.
7. No bare "Yes": the takeover, helper and start permissions keep their forms behind "Permissions and settings".
8. "Free up space…" stands only beside a disk reason, and opens today's question.
9. Pause and Restart as today, the question first.
10. "Permissions and settings" is a door, not a merger.
11. Offline is not stopped, and no figures are not zero. The four sets of the health view stay.
12. to 14. As written. "Start here" stays beside a warning; the row's menu takes the fuller set of abilities.
15. On the desktop a click opens the row in place (a move, named to the maintainer). "+N" and the faces lead to the hidden ones.
16. On the phone a machine's version stands at the right of its name; only a row with something to press takes a second line. The chosen tab
    is scrolled into view, whichever it is.

---

# The list

Read on AERO, 2026-12-26. Current source: main `5c572e650` plus agent-5's staged round-30/test work; the machine components below are unchanged by that work. Drawing: the local `36-new-look` copy in `target/aero-tools/newlook/docs/ux/mockups/2026-12-new-look` (`more.js:13–22`, README and plan slice 7). This is a source comparison; no browser, screenshots, tests or product edits were used. Later drawing revisions need the same check.

## A. No place drawn; decide before building

1. **Jobs are a tab name and a count, with no job page drawn.** Today's machine has running/queued jobs, Cancel with a separate Keep/Stop question, ended jobs folded behind a count, their Output popover, permission/refusal/expired-output states and a link to the job's agent. The job row also carries CPU, memory, elapsed time, memory-cap failure and exclusive-run facts. Keep them on the new Jobs page, not just its number. `components/MachineJobs.tsx:99,139,145,160,191`; `scripts/reachable.json`: `machines.jobs`, `machines.job-output`, `phone.machines.jobs`.

2. **Updating the machine program and updating agent programs are different actions.** The drawing has a version, Stable and an Updates tab, but no shape for Check versions, per-kind Check/Update, Update all agents on one machine, Update all agents across machines, Update machines or Update everything. Keep their distinct scopes, release/channel warnings, Linux checks, administrator commands and results. `components/AgentSelfUpdate.tsx:156–183`, `MachineAgentUpdates.tsx:172`, `NetworkView.tsx:200–213,263,284–287`; rows `layout.machines-update`, `machine.update.maintenance`, `gallery.linux-update-check`, `gallery.update-left-images`.

3. **No forgotten/old-machine section or removal action.** Today old machines have their own folded list with Manage, Forget one and Clean up old machines; an offline machine's Updates page can Forget it. The question preserves the choice about its return and the result per machine. The README's machine-menu list does not name Forget. Put these somewhere explicit; do not make a machine disappear because its new row is small. `NetworkView.tsx:268–279,490–493`, `components/ForgetMachines.tsx:16,106`.

4. **No pending join request or new-machines window.** Add a machine is drawn, but its destination is not: join code/command, opening and closing the join window, the owner's pending requests, trust choice, the second Allow press and expired/offline states. Keep the existing owner/viewer limits and confirmation count. `shell/MachinesPlace.tsx:127–141`; `NetworkView.tsx:206,229`; `components/PairRequest.tsx`. This is a preservation requirement, not a proposal to alter enrollment.

5. **The phone has no opened row.** `more.js:17` calls `mopen()` only for a desktop demo machine. Yet the README places actions and Permissions and settings inside that opened row. Show where a phone user opens those controls, and keep direct addresses to Overview, Updates, Permissions and Settings plus the missing-machine Back link. `shell/machineItem.ts:9–45`, `phone/phoneMachineTabs.test.tsx`; rows `phone.machine.*` and `layout.phone-machine-actions`.

6. **The drawing shows just three resource consumers with no way to reach the rest or sort.** Today Agent, CPU and Memory are sort buttons; every name opens its agent; all measured agents are present, with totals/the rest of the machine, process count and left-running count. Unmeasured agents are still reachable separately. Keep a named route to the whole list and its sorting; no silent top-three cap. `components/MachineAgentUse.tsx:17–44,59–70`, `NetworkView.tsx:457–466`; rows `machines.agents-use`, `phone.machines.agents-use`.

7. **Static "Can take over: Yes" is not the existing permission controls.** Today there are grant/end permission to take over, automatic-takeover setup/off and its confirmation, standing helper grants with Revoke, plus start-agent grants with Set/Change/End/Stop and the project, role, kind, folder, count and expiry choices. The menu inventory omits these. The Permissions and settings door can retain them, but its destination needs an explicit inventory. `NetworkView.tsx:117–122,291–294,449–451`; `components/AutoTakeover.tsx`; `HelperGrants.tsx:86`; `StartGrants.tsx:117–125,281–330,450–491`.

## B. A drawn action must keep its present meaning

8. **"Free up space" must open the existing cleanup choices.** It is drawn whenever an online row has any `note`, not specifically a disk reason (`more.js:14`). It must not be offered as a disk cure for a CPU/RAM warning, and it must not delete on the row press. Today's dialog separates removable worktrees, kept worktrees, selected folder outputs and Clean build output; Keep stays the initial safe action. Source names and byte totals matter. `components/WorkspaceCleanUp.tsx:162–212`; row `machine.clean-up.folders`. This does not propose a new general disk cleaner.

9. **Pause and Restart retain their separate questions and live progress.** Buttons are drawn, but current pause panels/actions and restart states are not. Keep who is affected, the distinction between hub and machine, capability/old-version refusals, link-loss/stale disabling, Cancel initially focused, Windows' resume explanation and the dialog that survives the disconnect. Never turn either into an immediate action. `NetworkView.tsx:418,438–443`; `components/PauseAgents.tsx`, `PauseAgentsDialog.tsx`; `RestartMachine.tsx:34–37,143–144`; row `machine.pause-agents`.

10. **"Permissions and settings" is a door, not a merger of meanings.** Preserve the four current detail parts and their addresses. Settings includes Rename, Copy machine ID, Agent settings and the person's machine colour (including Custom colour). Permissions includes MachineFlow's read/copy/change path and the typing-policy facts; an inability to change from this window must not look editable. `NetworkView.tsx:425–430,445–451`; `components/MachineFlow.tsx:87,111`; `shell/machineItem.ts:9–14`.

11. **Offline is not stopped; no figures are not zero.** Keep certificate-expired/rejoin instructions, last seen, the warning about agents still running while away, stale figures and their age, and the window-link-down state. The all-machine health view currently distinguishes needs-a-look, fine, no-figures and offline, with independent fold buttons; the new All view needs equivalent access to all four sets. `components/JoinAgain.tsx:14`; `NetworkView.tsx:479–489`; `shell/MachineHealth.tsx:123–180`. A live resource reading is not available for every row in the real data.

## C. Existing destinations/facts to retain behind the new doors

12. Plans stays linked to the same machine/agent/project plan facts and scope, and Map stays the Office view rather than a second unrelated map. Existing `#/machines`, `/plans`, `/map`, and encoded machine IDs keep their meanings; new Jobs/Updates addresses must not steal an existing machine ID. `shell/MachinesPlace.tsx:151–198`, `shell/machineItem.ts:19–45`, `shell/places/usage/index.tsx:260`.

13. Preserve standby-following/check commands, RootStep actions still needed as administrator, older keeper notices, isolated agent account-folder notices, kept-team facts and tunnel facts. They currently have a reason and a destination, not just a standby badge. `NetworkView.tsx:212–213,395,407,420–422,455` and its `RootStep`, `AgentNamespaces`, `StandbyFollowingLine`, `MachineKeptTeams`, `TunnelLine` children; row `machine.standby-check`.

14. The opened row keeps Start here even when a disk warning makes Free up space its primary action. New terminal, Rename, Copy ID, Agent settings, Update to, Pause, Restart and Cleanup are covered by the README's menu promise, so they are not claimed missing here. Their online/owner/capability gates still apply. The actual row menu currently has fewer abilities than a focused machine's menu; the new drawing should say which it adopts. `NetworkView.tsx:321–347,385–388`.

15. The phone must retain tap targets, full action names, keyboard/focus restoration on dialogs, named menu groups and all existing reachable rows. Row clicks currently navigate; opening an inline row is a planned before→now move, so name that move explicitly for the maintainer. The two shown project names plus `+N` and the avatar stack need an actual route to their hidden agents/projects rather than becoming dead decorative facts.

16. Also today, found by agent-12 on 2026-12-28 and named here so that they are not lost: Rename and Copy machine ID work for an offline machine;
after Restart the dialog keeps Close and gives the focus back where it was; a Mac that does not come back after an update gets the hint about
macOS's Local Network permission (`machine-local-network-title`, in the machine's page and in the update dialog); and where a release is not kept,
the command to run by hand is shown. Where each stands: the table "Machines: the places the pictures leave out" in the README.

## Reachable rows to walk on the exact built tree

`place.machines`; `machines.health`, `.plans`, `.agents-use`, `.jobs`, `.job-output`, `.map`, `.map.canvas`; `machine.update.maintenance`, `.pause-agents`, `.clean-up.folders`, `.standby-check`; `layout.machines-update`, `layout.phone-machine-actions`; `phone.disconnected.machines`, `phone.machines`, `.machines.agents-use`, `.machines.jobs`, `.bar.machines`, `.more-from.machines`, `.map-flat`; all `phone.machine.overview/updates/permissions/settings`, `.address.*`, `.missing`, `.missing-back`; and `phone.tap.machine-agents`. Keep the job/maintenance gallery rows as well. This report does not remove or rewrite any row.

No implementation begins on the new look before the maintainer's decision and the shared kit/shell slices.
