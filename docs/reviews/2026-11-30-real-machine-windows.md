# Real-machine run on Windows, 2026-11-30 (RM-61 to RM-65)

The Windows run of the five newest entries of [the real-machine checklist](real-machine-checklist.md) (mesh task t-315, the Windows
part of t-308), after [the macOS run of the same day](2026-11-30-real-machine-macos.md). It was run by an agent session (Claude Code)
on WHITE, which also runs its own Agora node. Every step used a disposable `AGORA_HOME` inside the run folder and its own hub on
127.0.0.1:7453, started outside the agent session's kill-on-close job (`Win32_Process.Create`, as the safety rules say), and stopped
only processes the run had started (checked by command line, and `agora status` naming the run folder before every `agora down`).
WHITE's own node, its holder and its agents were not touched.

- **Agora:** 0.3.47 (the installed binary); `agora-fake-agent` built from the `v0.3.47` tag (release profile).
- **Machine:** WHITE, Windows 11 Pro 10.0.26300, AMD Ryzen 9 9950X3D (32 logical), 126 GB; Shells are Windows PowerShell 5.1.
- **Browser:** Chrome 158 driven by Playwright (CSS 1440×900 at 100 %), its own profile, trusted on the run node through S4.
  **Terminal client:** `agora tui` run inside a Shell of the run and driven through the window's terminal (a pseudoconsole).
- **Run folder:** `$RM` = `.temp_files/rm-20261130w` in the checkout (git-ignored); manifests `shell`, `rm-acp`, `rm-acp-resume`,
  `rm-chat` and `rm-probe` (S2, the Windows forms) in `$RM/home/manifests`; `machine.toml` written by hand with S1's answers, since
  the front door asks them only at a terminal.
- **Result:** 5 pass, 0 fail, 0 skip (RM-62's person-only part not run). One defect found (the agent's full view shows no notice
  when the machine refuses an answer, below), fixed separately. Three checklist steps corrected in this push.

## Results

- **RM-61** **pass**: `rm-acp-resume` (agent-1) and a Shell (agent-2) in `$RM/proj`, both through the holder. The run's node and
  holder were killed (`Stop-Process -Force`, by the ids from the run's own process list: since M2.6 `agora down` keeps the agents on
  Windows, so RM-20's Windows step no longer ends them; corrected). The supervisor started the node again (restart 1 of 5) and it did
  not bring them back. `agora agent list`: `agent-1 rm-acp-resume idle interrupted resume` and `agent-2 shell unknown interrupted
  start-again`, in id order. `agora agent resume agent-1`: "Resumed agent agent-1 in …\proj". `agora agent resume agent-2`: "Error
  agent.session_missing: agent-2 cannot continue its own session. Start it again instead." (exit 1). With `--again`: "Started agent
  agent-2 again in …\proj (a new conversation)".
- **RM-62** **pass** (the fake-agent part): `rm-acp` (agent-3), `ask-kinds allow_always,allow_once`. The request floated as the "needs
  to be read in full" card; Review showed Deny / Allow always / Allow and "rm-acp · slate remembers this answer and will not ask
  again for what it counts as the same request. It decides what that covers and how long it keeps it, which may be longer than this
  session." Allow always: "Permission given; the agent remembers it", the agent replied `selected:allow_always`, and "Asks less"
  showed in the header and the composer. The same prompt again, answered in `agora tui`: N, Enter, Alt+A ("y allows it · A allows it
  always (the agent remembers it) · n denies it · any other key leaves it waiting"), `A`: the client first said "This device is not
  trusted by that machine yet. On that machine run: agora node trust tui-565e40 …" (as on macOS); after `agora node trust --from-hub`
  with the fingerprint compared (`cff7-ad4a-7ab1-95bb-9d13-6057`, the device named "Terminal on WHITE") the answer went through:
  "Allowed always; the agent remembers it and decides for how long.", "was allowed always", `selected:allow_always`, `[asks less]`.
  The person-only part (an agent that remembers the answer) was not run.
- **RM-63** **pass**: two Shells in `$RM/proj` (agent-2, agent-4); as agent-2 through S5, `send_message` to `#rm` "RM-63 hello"
  (`message_id` returned). Team chat (the "Team chat" tab of the right panel) showed "shell · rose to #rm RM-63 hello" at once; after
  a reload and in a second tab, there with no new message. `agora down` ("4 agents keep running") and `agora --ui none` with the first
  tab open: sampled every second for 30 s, the message was there in every sample; the tab reconnected ("1 machine online"; its only
  console errors were the refused reconnects while the hub was down) and a fresh tab after the restart showed it too. The checklist
  said Windows' `agora down` ends the Shells; since M2.6 it keeps them (corrected).
- **RM-64** **pass**, the click checked with the terminal client: agent-4 (shell · sky). 1: `clear; 1..300`; after a reload and in a
  second tab the window scrolled back to `1`; the terminal client's panel ("2 shell · sky") scrolled back to `1` with "↑ 252 lines back
  · type to go back down". 2: the PowerShell form of the step turned the alternate screen and the bar cursor on (a late window and a
  second tab drew `xterm-cursor-bar` once focused), but no window ever turned mouse reports on, also one attached while the program
  ran: on Windows the pseudoconsole keeps a written `ESC[?1000h` to itself and asks the terminal for mouse reports only for a program
  that asks its console for the mouse (`SetConsoleMode`). `agora tui` asks that way: with it running in agent-2, a reloaded window and
  a second tab came back with mouse reports on (`enable-mouse-events`), and a click on a row of its list selected it (step corrected
  to check the click that way on Windows). 3: the loop printing `$k.Key` (a pseudoconsole turns the wheel's arrow keys into key
  events, which have no character, so the step's `[int]$k.KeyChar` printed 0): after a reload, in a second tab and in the terminal
  client on the Shell's tab, one notch up and one down printed `UpArrow UpArrow UpArrow DownArrow DownArrow DownArrow`, no history
  recall and no mouse reports. The Shell was put back with `[Console]::Write("$e[?1049l$e[0 q")` (the block cursor came back).
- **RM-65** **pass**: a request (`rm-chat` agent-5, `ask`), a failed agent (`rm-chat` agent-6, `crash` six times: "The agent stopped
  unexpectedly again after 5 restarts (last exit code 3), so Agora stopped starting it again.", its input box off), `rm-probe`
  (agent-7) started from the window with How it acts "Don't ask" (the dialog "Let the agent act without asking?" > "Start without
  asking", then Start), and Close agent from the command search ("Close agent: rm-acp · slate": "Close rm-acp · slate? Ends this
  agent. …") left with "Keep it running". In Light and Sand (light scheme) and Dark, High contrast, Large text and Slate (dark scheme,
  the system's preference emulated): amber only on the request (the "Needs you" tile, the card, the agent's spinner and dot, the
  bell's count, "1 needs you"); `rm-probe · teal` carries a red bolt named "Runs without asking: Started so that it acts without
  asking you first"; the Failed tile's mark, the "Failed" tag with "Exit code 3" and the failed mark under Closed are red, as is the
  Close agent button; "Fake 1", the folder and branch tags are neutral (there were no change counts to see); all text readable, also in Large text. High
  contrast's own accent is yellow (Allow, Customize, the selected filter), not the "needs you" colour, as macOS saw for its focus ring.

## Found during the run

- **The agent's full view showed nothing when the machine refused an answer (fixed separately).** Before S4, "Allow always" on the
  request in the agent's own view did nothing visible: the machine did not trust the browser, the answer was refused
  (`approval.signature_invalid`), and the window's notice for it ("This device is not trusted by that machine yet. …") is drawn by Home
  and the phone views but was not given to the full view (`Focus`), so the request just stayed. Seen twice (the second time on
  purpose, with the browser untrusted again on the run node). Home already showed the notice.
- **The failed agent's own header said "Finished".** After the sixth crash its conversation said Agora stopped starting it again
  (exit code 3) and Home counted it under Failed with a red "Failed" tag and "Exit code 3", but the header of its own view read
  "Finished" where RM-13 expects "Ended with an error (exit code 3)" (in follow-ups).
- **Checklist steps corrected in this push:** RM-20 (Windows' `agora down` keeps the agents since M2.6: end them by killing the node
  and its holder), RM-63 (the same for the Shells), RM-64 (on Windows the click is checked with the terminal client, and the
  PowerShell loop prints key names).

## Clean-up

`agora down --agents` with the run's `AGORA_HOME` (its status named the run folder): "Stopped 6 agents", the run's node and hub and
their supervisors ended, and no process naming the run folder was left. The browser was closed. The run folder stays in the git-ignored
`.temp_files/` of the checkout.
