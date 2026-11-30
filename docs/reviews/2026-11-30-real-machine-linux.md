# Real-machine run on Linux, 2026-11-30 (RM-61 to RM-65)

The Linux run of the five newest entries of [the real-machine checklist](real-machine-checklist.md) (mesh task t-316, the Linux
part of t-308), after [the earlier Linux run](2026-11-21-real-machine-linux.md). An agent session (Claude Code) ran it on
`gmktec-ubuntu`, which also runs its own Agora node, linked to the hub on blackview. Every step used a disposable `AGORA_HOME`
inside the run folder and its own hub on 127.0.0.1:7443. Only processes the run had started were stopped, each checked by its
command line and environment first. The machine's own node, its agents and `~/.agora` were not touched.

- **Agora:** 0.3.47 (the installed binary). `agora-fake-agent` was built from the `v0.3.47` tag (release profile).
- **Machine:** gmktec-ubuntu, Ubuntu 26.04 (Linux 7.0), x86_64, bash.
- **Browser:** Chromium 1255 (Playwright's build) driven by `playwright-core` 1.65.0, headless, CSS 1440×900 at 100 %, dark unless
  a step says light. One profile inside the run folder, trusted on the run node through S4.
- **Terminal client:** `agora tui` at 160×42 under `script(1)`. Its screen was read back by replaying the captured bytes into
  `@xterm/headless`.
- **Run folder:** `$RM` = `~/agora-rm-20261130T222605-XRPU` (deleted after the run). Manifests `rm-acp`, `rm-acp-resume`,
  `rm-chat` and `rm-probe` (S2) were in `$RM/home/manifests`.
- **Result:** 5 pass, 0 fail, 0 skip. RM-62's person-only part was not run.

## Results

- **RM-61** **pass**: S1 with `--resume ask`; `rm-acp-resume` (agent-1, told "remember RM-61") and a Shell (agent-2) in
  `$RM/proj`.
  - A `kill -9` of the node alone did not interrupt them: the holder kept both. The supervisor started the node again after 30 s,
    and it took them back as running.
  - RM-20's way, `kill -9` of the run's node and of its holder `agora hold --home $RM/home`, did interrupt them. The supervisor
    brought the node back without the agents, and `agora agent list` printed `agent-1 rm-acp-resume idle interrupted resume` and
    `agent-2 shell unknown interrupted start-again`, in id order.
  - `agora agent resume agent-1`: "Resumed agent agent-1 in …/proj". Its next answer still had "remember RM-61" in its
    `acp-history.txt`.
  - `agora agent resume agent-2`: "Error agent.session_missing: agent-2 cannot continue its own session. Start it again instead."
    (exit 1). With `--again`: "Started agent agent-2 again in …/proj (a new conversation)".
- **RM-62** **pass** (the fake-agent part): `rm-acp` (agent-3), `ask-kinds allow_always,allow_once`.
  - In the window, the agent's view shows the request card with "Deny / Allow always / Allow" and the note "rm-acp · amber
    remembers this answer and will not ask again for what it counts as the same request. It decides what that covers and how long
    it keeps it, which may be longer than this session."
  - After Allow always: "Permission given", the agent's `selected:allow_always`, and "Asks less".
  - The same prompt again, answered in `agora tui` (N, Enter, Alt+A, `A`): the first try said "This device is not trusted by that
    machine yet. On that machine run: agora node trust tui-160052 …". After `agora node trust --from-hub --yes --fingerprint …`
    for the listed `tui-160052`, the same keys gave "was allowed always" and `selected:allow_always` in its chat, and the row shows
    `[asks less]`.
- **RM-63** **pass**: two Shells in `$RM/proj` (agent-2, agent-4). As agent-2 through S5, `send_message` to `#rm` "RM-63 hello"
  (a `message_id` came back).
  - Team chat (the button named "Team chat, 1" in the right rail) showed it. It was still there after a reload and in a second tab.
  - `agora down`, then `agora --ui none`, with the first tab open: the four agents (two Shells, two ACP agents) kept running with
    their holder. The first tab, sampled every 2 s for 150 s from before the stop, showed the message in every sample, and a new
    tab after the restart showed it too.
- **RM-64** **pass**, the cursor shape in the window only.
  - **1. History:** `clear; seq 1 300` in a Shell. A fresh load, a reload and a second tab each scrolled back to `1`. The terminal
    client's panel scrolled back to `1` with "↑ 261 lines back · type to go back down".
  - **2. Click:** `printf '\033[?1049h\033[?1000h\033[6 q'; cat -v`. A click printed a mouse report in a fresh load, after a
    reload and in a second tab (`^[[M {2^[[M#{2` each), and xterm's cursor had `xterm-cursor-bar`. In `agora tui` a click printed
    `^[[M ?+^[[M#?+`.
  - **3. Wheel:** Ctrl-C, then `printf '\033[?1000l'; cat -v`. In a fresh load, after a reload, in a second tab and in
    `agora tui`, a wheel notch up and one down printed `^[[A^[[A^[[A^[[B^[[B^[[B`: arrow keys, three a notch, and no mouse reports.
  - The Shell was put back with Ctrl-C and `printf '\033[?1049l\033[0 q'`.
- **RM-65** **pass**. The four things to look at:
  - a request: `rm-chat` agent-5, `ask`;
  - a failed agent: `rm-chat` agent-6, `crash` after each restart until it stayed ended, in Closed as "rm-chat · rose" with the red
    failed mark and "Failed, Exit code 3";
  - `rm-probe`, started from the window with How it acts "Don't ask", then "Start without asking", then Start (its probe file shows
    `--fake-skip-permissions`);
  - Close agent from the command search ("Close agent: rm-probe"), left with "Keep it running".

  In Dark, High contrast, Large text and Slate (dark scheme) and in Light and Sand (light scheme):
  - amber is on the request only: its row's dot and spinner, the Needs you count and card, the bell's count, "1 needs you";
  - the `rm-probe` row carries a red bolt named "Runs without asking: Started so that it acts without asking you first";
  - the failed mark, "Failed" and the Close agent button are red;
  - change counts, "Fake 1" and the folder and branch tags are neutral, and all text is readable.

  As on macOS, two yellows are not the "needs you" colour: the agent named "rm-acp · amber" has that name's colour on its avatar,
  and High contrast uses yellow as its accent (Allow, Customize, the selected tab, the focus ring).

## Found during the run

- **The terminal client had no machine name on Linux too.** The device registered as "Terminal on " (`tui-160052`) because bash
  does not export `HOSTNAME`. Already fixed on main by 5d104304 (the macOS run), so nothing new.
- **Driving `agora tui` through a pipe ends the agent in front.** When the pipe feeding `script(1)` closes, `script` passes an end of
  input (Ctrl-D) to the terminal client, and the client gives it to the agent whose tab is open. The first Shell (agent-2) ended
  that way, so RM-64 used the second (agent-4). This is a matter of how the run was driven, not of Agora: keep the pipe open past
  the `timeout` that ends `script`.
