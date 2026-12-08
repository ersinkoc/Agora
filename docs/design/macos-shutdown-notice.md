# macOS shutdown notice

Decision input for the macOS power-off notice ([decided yes](../backlog/decisions.md#decided-waiting-on-the-build), 2026-12-08) · 2026-12-08 · t-4579

The node already catches `SIGTERM`, `SIGINT` and `SIGHUP` on Unix. Its stop path writes the ledger, usage and event log, drains the last
conversation batch when time allows, and has a five-second process deadline. `agora --ui none` can start the supervisor in a detached
POSIX session, and the terminal holder is a separate process that can outlive a node restart. `agora service` also supports an optional
LaunchAgent in the graphical login domain, which runs the supervisor. The supervisor forwards a stop to its node. Linux K19 additionally
checkpoints the inboxes, usage, ledger and event log on logind's `PrepareForShutdown`, with a delay lock and a cancellation signal.
[Architecture, persistence](../architecture.md#9-persistence) · [ADR-0079](../adr/0079-a-terminal-holder-keeps-agents-alive-when-the-node-stops.md)

## Available hooks

| Hook | Coverage and time | Dependencies and a check without power-off |
| --- | --- | --- |
| `SIGTERM` from `launchd` | Apple documents termination of jobs it started at session teardown, including a LaunchAgent on logout, and system daemons on shutdown. A GUI LaunchAgent can use that path when an orderly restart or power-off tears down its session. The installed macOS 27.2.1 `launchd.plist(5)` describes `ExitTimeOut` as the interval from `SIGTERM` to `SIGKILL` when stopping the job and calls the default system-defined. The generated job sets no override. The interval applies to the supervised job, and delivery order relative to the holder and agents is unspecified. A foreground or detached node can handle a delivered signal, with no documented job grace period for the shell-launched process. | Existing Unix signal path and supervisor, with no new dependency. Send `SIGTERM` to a disposable foreground node and a disposable detached supervisor, then check persisted state and restart behavior. Use `launchctl bootout` on a uniquely labelled test LaunchAgent in a disposable login session to measure the supervisor-to-node path and job stop interval. |
| `IORegisterForSystemPower` | A process can register for sleep and wake without a desktop window. `kIOMessageCanSystemSleep` is for idle sleep, and `kIOMessageSystemWillSleep` covers impending sleep. Apple documents up to 30 seconds for the sleep acknowledgement in QA1340. `kIOMessageSystemWillPowerOff` and `kIOMessageSystemWillRestart` are excluded from user-space notification clients, so the API offers no shutdown lead time in either launch mode. | IOKit and CoreFoundation with a notification run-loop source. The installed SDK's `IOMessage.h` distinguishes the callback classes. A standalone C registration probe can check synthetic callback dispatch, or idle sleep can check delivery in a disposable VM. Either checks sleep plumbing only. |
| `NSWorkspace.willPowerOffNotification` | AppKit posts this through the shared workspace's notification center for a user's logout or power-off request. The notification has no reason payload. A foreground or detached node in the graphical login session, or a GUI LaunchAgent, is a candidate if a run-loop probe proves delivery in that context. Delivery in an SSH-only context, on restart, and ordering relative to agent exit all need evidence. `extendPowerOff(by:)` grants zero milliseconds according to Apple. Treat any time between receipt and termination as best effort. | AppKit and Foundation with a serviced run loop in the login session. Test registration and one-shot dispatch with a synthetic notification, then measure real delivery on logout in a disposable GUI login session with no other work running. Across foreground, detached and GUI LaunchAgent variants, record receipt, agent exit and `SIGTERM`, including a cancelled logout attempt. |
| Desktop app (Tauri) | An open desktop app has an AppKit run loop and could observe the workspace notification. Its existing `ExitRequested` handler saves the window frame. AppKit's `applicationShouldTerminate` can defer an app's own termination until it replies, but this provides no documented node-wide grace period. Ordinary app exit is also separate from ending the node's login session. A closed app, headless node or remote node gains no coverage from this hook. | Existing desktop runtime plus native AppKit integration if pursued. Test a synthetic workspace notification and app quit separately against a disposable node. The quit check must leave the node and holder running. A test-user logout can measure whether the app sees the notice earlier than the node. |

[Apple launchd job lifecycle](https://developer.apple.com/library/archive/documentation/MacOSX/Conceptual/BPSystemStartup/Chapters/CreatingLaunchdJobs.html) ·
[Apple IOKit sleep and wake guide](https://developer.apple.com/library/archive/qa/qa1340/_index.html) ·
[IOKit shutdown message](https://developer.apple.com/documentation/iokit/kiomessagesystemwillpoweroff) ·
[IOKit restart message](https://developer.apple.com/documentation/iokit/kiomessagesystemwillrestart) ·
[Workspace power-off notification](https://developer.apple.com/documentation/appkit/nsworkspace/willpoweroffnotification) ·
[Workspace power-off extension](https://developer.apple.com/documentation/appkit/nsworkspace/extendpoweroff(by:)) ·
[AppKit termination delegate](https://developer.apple.com/documentation/appkit/nsapplicationdelegate/applicationshouldterminate(_:))

## Recommendation and build cards

1. **Measure the existing stop path.** After the maintainer decides to proceed, test a disposable node with a fake agent and separate
   data folders. Record monotonic timestamps for supervisor and node `SIGTERM`, holder and agent exit, and checkpoint completion.
   Reopen the data to verify checkpoint integrity and that an agent interrupted by the stop is offered for resume. Include the detached
   front-door start and the LaunchAgent test above. If the measured ordering preserves the state, keep the existing stop path.
2. **Probe the GUI notice if the signal test exposes a gap.** Use a small native observer outside the product. Compare the three GUI
   launch modes and an SSH-only control in a disposable environment. A synthetic notification checks wiring only. Logout can establish
   the order and available time for login-session teardown. Reserve power-off and restart claims for an explicit later check in an isolated
   macOS VM. Require repeatable delivery ahead of agent exit and sufficient time for a useful local write before building the observer.
3. **Add a best-effort checkpoint only if the probe supports it.** Keep new macOS-specific code in `crates/agora-platform/src/macos.rs`.
   Start with system-framework bindings and justify any crate dependency before adding it. Hand the notice off the run loop to the node's
   existing local checkpoint, bounded to the K19 three-second target with no wait for the hub. Coalesce duplicate notices and retain the
   existing signal stop as the fallback. A logout request can be cancelled, so a tentative notification alone must not put the ledger in
   a permanent stopping state. Test duplicate and cancelled notices, an unavailable GUI session, and the race with `SIGTERM`.

## Step 1 results, 2026-12-09

On macOS 27.2.1 (26B131, Apple Silicon), a scratch debug build of `b4973d6c3` recorded signal-handler entry and the return of each
checkpoint phase on `CLOCK_MONOTONIC`. A `kqueue` observer recorded process exits. Each run used a fresh data folder and two
`agora-fake-agent` adapters. The sender put one unread message in the recipient's inbox over the fake agent's mesh relay. The
three launch paths were foreground `agora node run`, detached `agora --ui none` with a node-only configuration, and a disposable
GUI LaunchAgent running the same supervisor as `agora service`. The test sent `SIGTERM` directly or ran `launchctl bootout`, then
requested the agents' exit 20 ms after the first handler entry and the holder's exit after 300 ms. The foreground command used
no separate holder. The test unloaded each temporary job and removed its property list.

The table gives **min / median / max in milliseconds** over 10 runs per mode in the second batch. The fake adapter's usage was
pending before the signal in all 30 of those runs. Except for the first row, times start at the first `SIGTERM` handler entry
(in the foreground node or in the supervisor). Exit times describe when the observer saw the exits. Usage was checked in the
event log, and its disk sync is timed separately. The inbox phase measures the writer's return, while the message was verified
by reopening the file after the stop.

| Observation | Foreground | Detached | GUI LaunchAgent |
| --- | ---: | ---: | ---: |
| Stop request to first handler | 2.59 / 4.22 / 10.82 | 2.77 / 5.16 / 8.65 | 4.81 / 12.88 / 14.29 |
| Supervisor to node handler | N/A | 0.10 / 0.14 / 0.28 | 0.14 / 0.18 / 0.26 |
| Inbox flush returned | 5.38 / 89.07 / 104.33 | 29.36 / 63.13 / 84.44 | 20.48 / 96.31 / 220.03 |
| First usage flush returned | 5.42 / 89.23 / 104.46 | 29.42 / 63.24 / 84.64 | 20.59 / 96.44 / 220.23 |
| First ledger flush returned | 13.55 / 98.42 / 113.55 | 37.53 / 79.89 / 95.76 | 30.61 / 106.23 / 229.58 |
| First event log sync returned | 16.52 / 102.25 / 116.73 | 40.58 / 83.84 / 98.75 | 33.50 / 109.68 / 232.45 |
| Final usage flush returned | 30.12 / 110.71 / 155.69 | 83.86 / 115.01 / 136.26 | 186.34 / 265.83 / 412.47 |
| Final ledger flush returned | 30.15 / 110.75 / 155.79 | 83.88 / 115.07 / 136.29 | 186.45 / 265.94 / 412.56 |
| Final event log sync returned | 34.42 / 114.06 / 159.52 | 87.52 / 118.73 / 138.63 | 190.53 / 271.47 / 416.38 |
| Sending agent exited | 25.77 / 31.73 / 35.36 | 29.42 / 34.26 / 39.95 | 28.52 / 35.96 / 41.80 |
| Receiving agent exited | 28.36 / 33.95 / 41.62 | 31.09 / 37.85 / 44.61 | 31.15 / 41.53 / 49.48 |
| Node exited | 35.57 / 115.75 / 162.46 | 90.11 / 121.33 / 139.70 | 194.80 / 274.59 / 418.92 |
| Supervisor exited | N/A | 101.24 / 133.15 / 147.79 | 208.48 / 287.57 / 429.86 |
| Holder exited | N/A | 314.63 / 352.43 / 364.19 | 317.08 / 342.70 / 483.50 |

The ledger, usage totals, event sequence and checksums, and last transcript answer survived all 60 runs across the two batches.
Each time, reopening the data offered the interrupted recipient for Resume. It started a new process in the same session and
answered another prompt. The unread message was present immediately after stop in 18/20 foreground, 20/20 detached, and 18/20
LaunchAgent runs. In the four misses, receiver exit was observed 26.94–47.82 ms after the first signal, and the inbox phase
returned at 104.10–171.72 ms. The message had yet to reach disk at the stop request in each miss. All six controls with agent
signals held until 250 ms retained the message. An inbox belongs to its current run, and the next node start sweeps inboxes for
runs it could not take up. These checks cover what reached disk before reopening the node. [Inbox lifecycle](../../crates/agora-node/src/inbox_store.rs)

`launchctl print` reported `exit timeout = 5` with no `ExitTimeOut` override. In a separate scratch job that caught `SIGTERM` and
kept running, `bootout` reached the handler in 3.06 ms and the job exited 5.011 s after the handler. This is the observed job-stop
interval for this build and login domain. The test used simulated shutdown signals and checked local data after process exit.
Actual system power-off, restart and sudden power loss remain unmeasured.

### Why the inbox can disappear before the checkpoint

Each of the four missing inbox records had an `adapter.restarting` notice in the recipient's transcript before `agent.resumed`.
None of the 56 other stops or the six controls recorded a restart before resuming. The node records that it has caught a stop
signal immediately, but the thread that starts its shutdown polls that flag every 100 ms. The ledger already consults the flag
before it marks an agent ended. The supervisor can still process the adapter's exit during that interval. `Supervisor::tick`
publishes the stopped run on `Restarting` or `Exited`. `publish_run` sends `None` when the adapter is no longer running, and
the node's run hook passes it to `MeshServer::bind_handoff_run`. `InboxStore::unbind` removes the binding and both files. The
shutdown's later `flush_inboxes` has no bound run to write. [Stop watcher](../../crates/agora/src/main.rs) ·
[Supervisor tick](../../crates/agora-node/src/supervisor/lifecycle.rs) ·
[Run publication](../../crates/agora-node/src/supervisor/config.rs) ·
[Node run hook](../../crates/agora-node/src/daemon/node.rs) ·
[Mesh binding](../../crates/agora-node/src/mesh_server/server.rs) ·
[Inbox storage](../../crates/agora-node/src/inbox_store.rs)

**Step 1 verdict.** The signal path saved the ledger, pending usage, event log and conversation in every tested stop. To address the
inbox gap, first test the node's stop ordering directly. Put an unread message in the recipient's inbox, deliver the node's
stop signal and the recipient's exit before the stop watcher runs, then reopen the stopped node's data and verify the message.
Keep the inbox available for the checkpoint once the stop has been requested, before unbinding the run. Re-run the foreground
and LaunchAgent cases after that change. Defer the GUI notification probe until the ordering test and reruns show whether an
earlier notice is needed. Carrying inboxes across a **new** agent run remains a separate behavior decision.

## Shutdown ordering fix, t-4639

The regression test lets a fake adapter exit before catching `SIGTERM`, with the supervisor held until both have happened.
Previously, `Supervisor::tick` then published a crash and a pending restart, and the message was absent from the stopped node's
inbox file. The node now shares the ledger's check for a caught stop or an early shutdown notice. It leaves the run's inbox
bound until the shutdown checkpoint and skips crash and restart handling for an exit observed during the stop. On Linux, while
logind's notice is pending, the adapter's exit event is deferred. Each poll takes the queued events before it defers the exit
again, so there is one copy to process if shutdown is cancelled. A terminal's exit status remains readable until its terminal
handle is released. On Windows, the same platform predicate covers both the session-end notification and the named stop event.
[Adapter polling](../../crates/agora-node/src/supervisor/adapter.rs) · [Terminal exit status](../../crates/agora-node/src/terminal.rs)

The next node takes up only processes the holder reports as running and that match an interrupted ledger entry and its holder.
An exited process remains interrupted and can resume its saved conversation. Its old inbox is still subject to the existing
run-specific cleanup. [Holder take-up](../../crates/agora-node/src/daemon/workers.rs) · [Inbox contract](../specs/mesh-tools.md)

The revised fix passed **20/20 foreground and 20/20 GUI LaunchAgent reruns** with the same pending usage and 20 ms agent signal
offset. All 40 checkpoints kept the unread item, logged the full usage and transcript, and reopened the same conversation in a
new process. None recorded `adapter.restarting` during the stop. The last event log sync completed within 181 ms in foreground
and 492 ms under the test LaunchAgent. All test jobs were unloaded and their property lists removed. The existing macOS signal
path plus the ordering fix meets the tested checkpoint contract. A GUI notification probe is unnecessary for that contract.
The test did not simulate a hard power cut or perform a system restart.
