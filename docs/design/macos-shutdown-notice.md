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
