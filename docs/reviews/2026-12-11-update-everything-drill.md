# Update everything: the drill on disposable homes (ADR-0019 Amendment C, C3d, t-5509)

Date: 2026-12-11

Machine: blackview, Linux 7.0.0-44-generic (x86_64), Chromium 1248 (playwright-core). Debug builds of C3c on `main` at 486a01ce0 with
the fix below: every machine starts on 0.3.67, and 0.3.69 is the same tree stamped two patch versions higher by
`scripts/e2e-node-update-build.sh`, which now copies the web build into its clone, so the newer program serves the same window when a
hub runs it without `--web`. No release was cut and nothing of this machine's own Agora was touched: every file lived under a
temporary folder in `~/.cache` (`TMPDIR`), removed at the end, with no process left.

**Result: green, 19 of 19 checks, after one fix to C3b that the drill found.** macOS: green, 19 of 19 (see [macOS](#macos)).
Windows: not run yet. WHITE matters for `replace_executable` over a running hub's program.

## What it does (`scripts/e2e-update-everything.mjs`)

- **A test release key**, pinned by the hub (`<hub dir>/release-key`) and by each node (`<AGORA_HOME>/release-key`), and a local
  release host answering as the real one does (`--release-url`).
- **The hub's machine**, brought up by the front door (`agora --ui none` with `roles = ["hub", "node"]`): the hub and its node, each
  under `agora supervise`, both running the one program copy in that home. The window marks that node as the hub's machine
  (`hub_local`), and the hub offers `hub.restart.v1`.
- **One more machine**, enrolled and run by `agora supervise node`, with its own program copy.
- **A fake chat agent on each machine** (`agora-fake-agent --adapter`), which must answer after every case.
- **The window**, signed in as the owner in headless Chromium: Machines' release line, its **Update everything** and the dialog, as a
  person does.

## The cases and checks

| Case | Check | Result |
| --- | --- | --- |
| setup | a fake agent runs on each machine | pass |
| (a) 0.3.68, whose node never starts (`true`) | the dialog offers 0.3.68 | pass |
| | the window says 0.3.68 did not start on the machine and went back | pass |
| | the hub's machine runs 0.3.67 again | pass |
| | your Agora was not restarted (`run/hub.version` 0.3.67) | pass |
| | the other machine was not asked | pass |
| | both agents answer | pass |
| (b) 0.3.69 whose hub never starts (a script that ends `hub run` at once and runs 0.3.69 for the rest) | the dialog offers 0.3.69 | pass |
| | the window says "0.3.69 did not start, so your Agora went back to 0.3.67, and so did its machine." | pass |
| | the program of the hub's machine is 0.3.67 again | pass |
| | the hub's machine records 0.3.69 (that program's SHA-256) in `update-failed` | pass |
| | (waits) your Agora and the hub's machine run 0.3.67 again | pass |
| | the other machine was not asked | pass |
| | both agents answer | pass |
| (c) the good 0.3.69 (the release of (b) removed and published again) | the dialog offers 0.3.69 | pass |
| | the hub's machine, then your Agora's restart (the window reconnects by itself), then the other machine (the machines dialog it hands on to says it runs its new version) | pass |
| | the hub's machine, your Agora and the other machine run 0.3.69 | pass |
| | both agents answer | pass |

## What it found

- **The hub's machine stayed stopped after a hub put-back (C3b, Q4).** The hub's supervisor ends that machine's node when it runs the
  release put back. That node had run about a second, and its supervisor's restart rule takes an end within 10 s of the start for a
  refusal: "the local service ended 1 s after starting (signal 15), too soon to be a crash, so it is not started again". The fix:
  - the hub's supervisor first names that node in `run/node.back` (release and pid), and the node's supervisor starts the program now
    on disk at once, counted as no restart (`supervise-went-back` in its log);
  - supervisors run on until the machine's next start, so a node supervisor of an earlier release reads no such file. The node is
    therefore ended only once it has run 11 s, which that supervisor takes for a crash and starts again after its 30 s wait.
  - 0.3.68 never takes this path: nothing sends `HubRestart` before C3c's window.
- **Two polish points from its screenshots.** After a hub put-back the hub machine's row said "The machine runs 0.3.69 now." with a
  done mark; it now says "Went back to 0.3.67 with your Agora.". The machines dialog that continues Update everything showed the note
  "If one of these machines also runs your Agora…" although the window knows that machine and it is not in the list; the note is now
  shown only while the window cannot tell which machine runs your Agora.
- **A loaded machine.** One run stopped at setup: with two cargo builds beside it, the front door's 20 s wait for the node ran out
  (the supervisor goes on starting it). The drill now waits for the node itself.

Runs: two before the fix, both stopping at (b)'s wait for the hub's machine (the refusal above); one stopped at setup (load); one
after the fix, green.

## macOS

Date: 2026-12-11. Machine: the Mac, macOS 27.2.1 (26B131), arm64, Google Chrome 158. Debug builds of `main` at 4cb224634, by
`scripts/e2e-node-update-build.sh` (0.3.67, and 0.3.69 stamped and stripped). Both builds' web also carried the then-unpushed t-6175
flow editor (web assets only, nothing the drill uses).

**Result: green, 19 of 19 checks, on the first run.** Every check in the table above passed as on Linux. The stripped 0.3.69 still
runs and still verifies (`codesign -v`). The run's screenshots show the same window as on Linux: at the end of (c), the other machine
"0.3.67 → 0.3.69", "Its 1 agent keeps running.", "The machine runs 0.3.69 now.".

This Mac's own Agora runs as a login service (`~/Library/LaunchAgents/agora-node.plist`), so the drill was kept off launchd:

- The macOS login-service seam of debug builds (t-6052) was set: `AGORA_LAUNCH_AGENTS` to an empty scratch folder, and
  `AGORA_LAUNCHCTL` to the fake the standby tests use (it logs each call, knows no job, and refuses every change).
- The whole drill ran under `sandbox-exec`, which denied writes to `~/Library/LaunchAgents`, `~/.agora-lan` and `~/.agora`, and
  denied running `/bin/launchctl`. `TMPDIR` was a short folder in the home (Unix socket paths).
- Before and after, `~/Library/LaunchAgents` listed the same files and `launchctl list` the same Agora labels. The fake `launchctl`
  was never called, and its LaunchAgents folder stayed empty: the front door (`agora --ui none`) and both supervisors reach no login
  service. No process of the drill was left, and its temporary folder was removed.

