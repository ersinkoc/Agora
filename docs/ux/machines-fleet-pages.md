# Machines: Jobs and Updates (M7 b)

All, Plans, Jobs, Updates and Map share the Machines header. Plans keeps its existing body. A machine's Overview, Updates,
Permissions and Settings remain available under its own name, with the same actions.

On a phone, all five fleet tabs sit directly under the window header, before notices and the scrolling body. Their top edge stays
in the same place across All, Plans, Jobs, Updates and Map. The flat map retains its Map/3D/plan choices and Back. Office opened
from More keeps its existing frame. Desktop placement and each machine's own detail tabs stay as before. Phone page headers include
the top safe-area inset in both their padding and minimum height, keeping their controls below the notch on short screens too.

Jobs and Updates use the fleet root addresses `#/machines?view=jobs` and `#/machines?view=updates`. They round-trip through the
window's section field, with no machine item. Valid machine IDs such as `jobs` and `updates` keep their published machine paths;
legacy Plans and Map addresses retain their existing handling. Enrolled node IDs contain only letters, digits, dot, underscore and
hyphen. Slash/percent fixtures exercise parser robustness, not new accepted identifiers. Query parsing is restricted to the two
root page values; it never splits a machine ID.

## All: updates and opened rows

Each machine's All row names the update stage the window already holds, including an automatic update. Downloading, checking and
restarting name the target release. A machine that reports that release names its reported running version.
A reported build strictly newer than the target makes the stored update record obsolete, so its line becomes quiet, including an old
refusal or put-back. When the reported build equals the target or is older, a refusal or put-back keeps its priority and reason when known. A lost link labels the words as the last report;
it never marks an update stopped because the machine is away. After fifteen minutes without a new word, or after an old program comes
back without confirming the update, the row says the result is unconfirmed. These lines perform no update, retry or additional read.
Confirmed success becomes quiet ten minutes after its report's timestamp; the ordinary version stays in the row. Refusals, put-backs
and unconfirmed results have no display timeout. This uses the existing view/NetworkView clock, including the host clock passed to
the All body; no per-row timer is created.
The phone's existing cards show the same words; this does not introduce the separate compact phone list.

The opened All row and the groups the person opened or folded live in window UI memory. A visit to a machine, another fleet tab or
another place, or a switch between phone and desktop width, keeps them. Closing a row or folding its group remains the person's choice.
Closing or reloading the window clears these choices; there is no disk storage. Existing links, action buttons and confirmations retain their order.

## Jobs

The page groups the held jobs of every machine into Running, Waiting and Ended. Ended is folded initially. The identity of a row
includes both the machine and job ID; the agent resolver is restricted to that machine as well. Job output and cancellation use
the existing JobRow, JobOutput and JobActionsContext, including refusal and expired-tail messages, safe Keep focus, keyboard return
and the command that actually runs. No new job runner or approval path is introduced.

A machine's job state stays what it last reported when either link is lost. The displayed clock stops at the last received time,
the row explains that its facts are held, and job actions are disabled. The page never labels a running job stopped merely because
its machine is offline. The project link is explicitly the agent's current project, because the job snapshot does not contain its
own project or command line. Resource, memory cap, exclusive, CPU-time and ended-state facts retain the existing meanings.

## Updates

The two sections name the program on machines and the agent programs separately. NetworkView remains the owner of the release
offers, individual MachineUpdate, fleet update, Update everything and related confirmations. MachineAgentUpdates and the existing
agent fleet action retain version evidence, checks, updater plans and per-machine results. Entering this page mounts the per-machine
agent program views. Each connected machine's kinds and installed versions are read when Updates opens. A stale version cache may
start the node's policy-permitted local version probe, and the window polls briefly only while that reply is refreshing. Opening
the page does not start a remote update check, download or installation. These are explicit version reads, not a promise of no
queries. Offline machines remain named without querying or updating them; closing Updates unmounts its program views.

Details and Update keep their visible words at the beginning of their accessible names in English and Turkish. Each name also
identifies the machine; Update includes the offered version, so equal-version offers on two machines remain distinguishable.

Linux checks, administrator steps, kept-release and none-kept commands, standby notices, and a machine's existing maintenance page
remain reachable. The machine-detail link is present even when no update offer exists. An unknown version or absent offer is never
described as up to date.

## Before → now

| Existing door | Now |
|---|---|
| All machines: update machines | Same header action on All; also the machine-program section of Updates, with the same dialog owner |
| All machines: update agents | Same header action on All; the existing action is placed in Updates' agent-program section there |
| Machine Overview: jobs, Cancel and Output | Still there; the fleet Jobs page reuses the same row and handlers |
| Machine Updates: version, updater, pause, restart and cleanup | Still on the machine's own page; the fleet page links to it |
| Release and setup notices above All tabs | Retain their existing commands and actions; on phone the fleet tabs precede these notices |
| Plans second and Map third in All's tab strip | Plans stays second; Jobs and Updates precede Map, now fifth; existing bodies and routes remain |
| Machine Settings: colour dot | Same choice and visible dot, at least 24 × 24 press area with a fine pointer; existing 44 × 44 coarse target |
| Phone Machines: cards and each machine's own tabs | All now uses compact health rows; each machine's own four pages remain. Jobs, Updates and Plans retain their bodies; Map keeps its flat-map route. See [the phone inventory](machines-phone-pages.md) |
| Shared job styling in the desktop shell stylesheet | Same rules load with the shared job view, so phone and standalone job pages also receive them |

Validation for this slice must use its exact source: route and cross-machine identity regressions, job confirmation/output cases,
update scopes, reachable entries, Turkish native pictures in both themes at 1440 and 390, touch target measurements and the web gates.
