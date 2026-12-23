# The user's pages, followed on a Mac (t-13879)

On 2026-12-23 a new Mac user's path was followed sentence by sentence on macOS 27.2 (Apple silicon), with a debug build of main
`477c82051` in a scratch home: first start, first window, trusting the browser, first agent, a sign-in from a phone, the shell commands,
stop and start again, backup, stopping everything. The install command itself is in
[its own report](2026-12-23-mac-first-install.md).

## How

- The questions were answered in a real terminal (a pty). The window was Chrome without a visible window; the phone was a second browser
  of 390 × 844 px with touch, on the same Mac. The agents were plain terminals (**Shell**).
- A sandbox kept the maintainer's Agora, login entries and applications read-only, and `launchctl` and `open` were stand-ins.
- Every bold or quoted name in `docs/guides`, `docs/manual` and `docs/manual/tr` was compared with the program's own texts, and each one
  without a match was looked at by hand.

## What was right

The three choices and both questions of the first start, the first window's words, the trust question and its fingerprint, the start of
**Shell**, the agent's page, **Ask the owner to approve this browser** on the phone with its number and fingerprint, `agora status`, `down`
(agents kept), `agora` again (agents back), `down --agents`, `update --check`, `service status` and `remove`, `hub backup`, `doctor`, and
the exit codes 1, 2, 4 and 5 of `agora agent wait` or `prompt --wait` (0, 3 and 6 did not come up: a plain terminal never says a state).

In the terminal client: the first screen, the commands (Ctrl K), the theme list (`t`), the board (`b`), the layouts (`1`, `4`), the details
(`i`), starting (`s`, `f` with its trust message), leaving a tab (Ctrl+]). In a shell: `agora plugin new`, `pack` and `check`,
`agora hub plugin add`, `list` and `remove`, `agora agent standby`, and the refusals of `team show`, `task checkpoint` and
`node github connect` for things that are not there. From inside an agent: the examples of the mesh and board pages, run as printed with
the real task and lease ids.

## Corrected on the pages

| Page | It said | The program |
| --- | --- | --- |
| install | the computer is listed under **Machines** on the left | "1 machine online" at the bottom left |
| add-an-agent | **Known folders**, **Browse folders**, **Untested**, an old refusal text | **Known**, **Browse**, **Not tried in Agora yet**, today's text |
| add-a-machine | **My machines** | **Machines**, with a page for each machine |
| getting-started | "Separate worktree" | **Create an isolated working copy** |
| board (both languages) | **Choose several**, **Choose all** | a box on each card, **Select all** |
| layouts, github (both), README | **Office**, "How to read the office" | **Map**, **How to read the map** |
| README | places Needs you, Board, Changes, Office | Home, Agents, Projects, Team chat, Usage, Machines, Map |
| scripting (both) | three columns of `agent kinds`; `status` for any hub and node; `events` ends with its reader | a fourth column on some lines; only what `agora` set up; it ends at its next line |
| team, files (Turkish) | **Pano sorumlusu**, **Hub adresi** | **Görev listesi sorumlusu**; the field has no such name |
| mesh (both) | nothing of `machine_load`, `task_create_subtask`, `team_status`, `team_role` | all four are offered to agents |

`scripts/check-docs.sh` now checks the command names in `docs/manual` and its Turkish pages too.

`crates/agora-mesh` has a test that both mesh pages name every tool.

## Faults of the program

- **F518970, fixed here:** an agent stopped, or interrupted when its machine went down, and then started again was shown as Finished while it
  ran, once Agora restarted on its machine. The machine's record kept the earlier run's `done`. A test fails without the fix; the same steps by hand show it running now.
- **`agora doctor`** said the first release address that answers is used. The one that names the newest version is. Corrected in both languages.
- **F518972, fixed here:** `agora terminal attach agent-9` said "Agent t-agent-9 was not found", the machine's inner name of the terminal.
  It says the id as typed now; a test fails without the fix.
- **`agora tui` in a home where nothing is set up** told the person to run it on the machine their Agora runs on. It now also says that `agora`
  sets one up.
- **F518971, fixed here:** a plain terminal read "Idle" as a new one and "Unknown" once Agora restarted on its machine, in the window and the
  terminal client. It has no state to know, so it stays "Idle". An agent run by hand inside one still reads "Unknown" when its state is not known.

## Files of one's own in the terminal client

The pages' example keybindings, theme and layout files work as written. Then each got one mistake; the client started every time.

| Mistake | Said |
|---|---|
| keybindings: a comma left out, a key that is none, a request bound to a key | nothing at all; **F518973, fixed here:** a box at the start names it |
| keybindings: a command that is none | "Kept for the web window, not used here: ..." (a typing mistake reads the same) |
| theme: a colour by name, a token that is refused, a comma left out | **Theme** marks the file "can't be used" and lists each reason |
| layout: a comma left out | "this is not valid JSON" |
| layout: a wrong field name or direction | "this is not a layout this client can read", not where; **F518974, fixed here:** it names the first one, `root.children[1].panel` |

A file that is not JSON now names the line in all three (fixed here). Own keys worked, but the footer and the commands
kept showing the default ones (**F518975**, fixed here): they now come from the keys in force.

## Windows, first start

On WHITE, Windows PowerShell 5.1 and PowerShell 7 found the same 0.3.97 program and settings in a private profile.
Three first starts in hidden consoles used loopback, automatic resume, no login entry and one test agent each.
Closing the pseudoconsole left the hub, node and agent running in all three. Without a parent job, or with a job
that allowed its children to leave, they outlived the terminal. With a kill-on-close job that refused breakaway,
the command warned for both services and each log recorded the warning. Closing that job ended all three.

In the terminal client built from `477c82051` with the first seven changes for t-13879, a valid
`keybindings.json` with CRLF line endings worked with and without a UTF-8 BOM.
Removing the comma at the end of line 2 made both files report line 3 after connection, with a hint to check the line above.

## Not tried

- A real phone, Tailscale and a public address (one Mac, no second device); a passkey; the desktop app; the login entry itself, and an
  update to a newer release, in this walk. The update was tried separately on the same day, on another build.
- A real coding agent: its sign-in and its questions. GitHub and team commands on a real project.
