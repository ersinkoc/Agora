# Real-machine run on macOS, 2026-11-30 (RM-61 to RM-65)

The macOS run of the five newest entries of [the real-machine checklist](real-machine-checklist.md) (mesh task t-308), after
[the earlier macOS run](2026-11-21-real-machine-macos.md). It was run by an agent session (Claude Code) on the maintainer's Mac,
which also runs its own Agora node (`mac`). Every step used a disposable `AGORA_HOME` inside the run folder and its own hub on
127.0.0.1:7443, and stopped only processes the run had started (checked by command line first). The Mac's own node, its agents and
`~/.agora*` folders were not touched.

- **Agora:** 0.3.47 (the installed binary); `agora-fake-agent` built from the `v0.3.47` tag (release profile).
- **Machine:** an Apple M4 MacBook Air, macOS 27.2.1 (26B131), zsh.
- **Browser:** Google Chrome 158 driven by Playwright (headless, CSS 1440×900 at 100 %, dark unless a step says light), one
  profile inside the run folder, trusted on the run node through S4. **Terminal client:** `agora tui` at 160×42 under `script(1)`,
  its screen read back by playing the captured bytes into xterm.js.
- **Run folder:** `$RM` = `~/agora-rm-20261130T213054-ud7p` (deleted after the run); manifests `rm-acp`, `rm-acp-resume`, `rm-chat`
  and `rm-probe` (S2) in `$RM/home/manifests`.
- **Result:** 5 pass, 0 fail, 0 skip (RM-62's person-only part not run). One small defect found and fixed in the same push: the
  terminal client registered as "Terminal on " with no machine name on macOS (below).
- **Checklist steps corrected in this push:** RM-62 (the terminal client is a device to trust too), RM-63 (where Team chat is, and
  that it stays open across a reload), RM-64 (the terminal client draws its own cursor), RM-65 (where Close agent is).

## Results

- **RM-61** **pass**: S1 with `--resume ask`; `rm-acp-resume` (agent-1) and a Shell (agent-2) in `$RM/proj`; the node was killed
  (signal 9) and came back under its supervisor without bringing them back. `agora agent list`: `agent-1 rm-acp-resume idle
  interrupted resume` and `agent-2 shell unknown interrupted start-again`, in id order. `agora agent resume agent-1`: "Resumed agent
  agent-1 in …/proj". `agora agent resume agent-2`: "Error agent.session_missing: agent-2 cannot continue its own session. Start it
  again instead." (exit 1). With `--again`: "Started agent agent-2 again in …/proj (a new conversation)".
- **RM-62** **pass** (the fake-agent part): `rm-acp` (agent-3), `ask-kinds allow_always,allow_once`. In the window the request opened
  as the floating "needs reading" card; Review showed "Deny / Allow always / Allow" and the note "rm-acp · amber remembers this
  answer and will not ask again for what it counts as the same request. It decides what that covers and how long it keeps it, which
  may be longer than this session." Allow always: "Permission given; the agent remembers it", the agent replied
  `selected:allow_always`, and "Asks less" showed in its header, its card and the composer. The same prompt again, answered in
  `agora tui`: N, Enter (its chat), Alt+A ("A allows it always (the agent remembers it) · n denies it · …"), `A`: "Allowed always; the
  agent remembers it and decides for how long.", the chat shows "was allowed always" and `selected:allow_always`, the row
  `[asks less]`. The first try did nothing visible to the agent: the client said "This device is not trusted by that machine yet. On
  that machine run: agora node trust tui-690893 …"; after `agora node trust --from-hub` (fingerprint compared with the client's) it
  worked (checklist step corrected). The person-only part (an agent that remembers the answer) was not run.
- **RM-63** **pass**: two Shells in `$RM/proj` (agent-2, agent-4); as agent-2 through S5, `send_message` to `#rm` "RM-63 hello"
  (`message_id` returned). Team chat (the speech-bubble button in the right rail, "Team chat (1)") showed it at once; after a reload
  and in a second tab, there with no new message. `agora down` and `agora --ui none` with the first tab open: the four agents (two Shells,
  two ACP agents) kept running with their holder; the first tab, sampled every second for 30 s after the hub came back with no click,
  showed the message in every sample; a load, a reload and a second tab after the restart showed it too. The panel stays open across
  a reload, so clicking its button then closes it (my first reading said "not shown" for that reason; checklist step corrected).
- **RM-64** **pass**, the cursor shape in the window only: agent-2 (shell · mint). 1: `clear; seq 1 300`; a fresh load and a second
  tab each scrolled back (3 lines a wheel notch) to the command line and `1`; the terminal client's panel scrolled back to the same
  ("↑ 262 lines back · type to go back down"). 2: `printf '\033[?1049h\033[?1000h\033[6 q'; cat -v`; in a fresh load, after a
  reload and in a second tab, a click printed a new `^[[M P6^[[M#P6` (press and release) and xterm's cursor had `xterm-cursor-bar`;
  in `agora tui` a click printed `^[[M ?3^[[M#?3`. The terminal client draws its own block cursor and ignores the program's shape
  (known: [terminal fidelity](../ux/terminal-fidelity.md) item 4; checklist step corrected). 3: Ctrl-C, `printf '\033[?1000l'; cat
  -v` typed in the window; after a reload, in a second tab and in `agora tui`, a wheel notch up and one down printed
  `^[[A^[[A^[[A^[[B^[[B^[[B`: arrow keys, three a notch, no mouse reports, no history recall. The Shell was put back with Ctrl-C and
  `printf '\033[?1049l\033[0 q'` from the terminal client.
- **RM-65** **pass**: a request (`rm-chat` agent-5, `ask`), a failed agent (`rm-chat` agent-6, `crash` until it stayed ended: in
  Closed with the red failed mark), `rm-probe` started from the window with How it acts "Don't ask" (the dialog's own "Let the agent
  act without asking?" > "Start without asking", then Start), and Close agent (from the command search, "Close agent: shell · teal")
  left with "Keep it running". In Dark, High contrast, Large text and Slate (dark scheme) and Light and Sand (light scheme): amber
  only on the request (its row's dot and spinner, the card, the bell's count, "1 needs you"); the `rm-probe` row carries a red bolt
  named "Runs without asking: Started so that it acts without asking you first" (the row's tooltip ends "Runs without asking"); the
  failed mark and the Close agent button are red in all six; change counts, "Fake 1" and the agents' tags are neutral; all text
  readable, also in Large text. Two ambers that are not the "needs you" colour: the agent named "rm-acp · amber" has that name's
  colour on its avatar, and High contrast draws its yellow focus ring on "Keep it running". The page reported no errors.

## Found during the run

- **The terminal client had no machine name on macOS (fixed).** `agora tui` names its device "Terminal on <host>" from `HOSTNAME`
  or `COMPUTERNAME`. zsh, the macOS login shell, does not export `HOSTNAME`, so the device registered as "Terminal on " and the trust
  listing read "Terminal on  (tui-690893)". It now falls back to the machine's own name (`agora_platform::hostname`).
