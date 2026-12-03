# The guides tried on macOS by a newcomer, 2026-12-03 (roadmap M4.6, t-933)

An agent session (Claude Code) on the macOS machine followed [the guides](../guides/README.md) as written, in order: [Install Agora and
open it](../guides/install.md), [Start an agent](../guides/add-an-agent.md), [The task board](../guides/board.md) and [Add a
machine](../guides/add-a-machine.md). It had not written them. The guides were read from `main` on the day; the release was **0.3.52**.
[Work as a team](../guides/team.md) and [Reach your Agora from a phone or another city](../guides/remote-hub.md) were not part of
this task.

How it was run, and where that differs from a person at a Mac:

- **A scratch home for everything.** Every command ran with `HOME` set to a new folder, a `PATH` without the machine's own
  `~/.local/bin`, and no `AGORA_HOME`, so that the installer and `agora` touched neither the machine's own Agora (its node, holder,
  agents and login service) nor its shell files. Without that, the installer would have installed over the machine's own `agora`, as
  it says it does for a copy found on `PATH`.
- **No browser of the person's own.** `AGORA_NO_BROWSER=1` was set, and the window was a headless Chrome 158 (its own profile, 1440×900)
  driven by Playwright. So the setup printed its sign-in address instead of opening a browser, and the certificate warning of step 3
  was never seen (the headless browser ignores certificate errors).
- **No real coding agent.** No real agent, account or token may be used for a test run, so the board was tried with a fake structured
  agent (`agora-fake-agent --acp`) added as a manifest in the scratch home. A person would use Claude Code or Codex there.
- **One computer.** The second machine of [Add a machine](../guides/add-a-machine.md) was a second scratch home on the same Mac, joined
  by `127.0.0.1` (what `agora pair open` suggests for a hub on loopback). This Mac's `agora` has no Local Network permission (t-818), so
  step 1 (listening on the network) and the search of `agora join` could not be tried for real.

**Result:** every step of the four guides worked as written, or with a small wording difference. Three things are worth fixing: one
product problem (tasks shown twice once a project is on two machines) and two lines of the board guide that point to the wrong place.
The product problem was sent to agent-113.

## Install Agora and open it

| Step | What happened | Verdict |
| --- | --- | --- |
| 1. `curl … install.sh \| sh` | The guide's lines, for `aarch64-apple-darwin`: downloading, "Checksum and release signature verified", installed into `~/.local/bin`, "Added … to PATH in ~/.zshrc" and also in `~/.profile`, the two "Next" lines. | as written |
| 2. `agora` in a project folder | The welcome question, `1`, Enter, Enter, then "Saved in …/machine.toml.", "Starting the hub…", "Starting the node…", "Start Agora when you log in? [Y/n]" (answered `n`: "Agora will not start by itself when you log in. `agora service install` sets that up whenever you want."). With no browser to open: "Open this address in your browser to sign in (it works once, for 10 minutes; …): https://localhost:7443/#code=…", as the guide says for a computer with no screen. | as written |
| 3. The window | Signed in by that address. The card "Confirm your Agora's address" (name, address, certificate fingerprint) with the fingerprint `agora hub fingerprint` prints; Confirm closes it. Home: "Your machines are ready. Start the first agent.", **Start an agent**, **Add a machine**, the machine under **Agents**, Online. | as written |
| Every day | `agora status` says the hub and the node, versions, address, agents running. | as written |

## Start an agent

| Step | What happened | Verdict |
| --- | --- | --- |
| 1. Start an agent | Machine (this one chosen), Working folder, **Known folders** "ersins-macbook-air · proj" with its path. Also a line "Create a shared project identity", which the guide does not mention. | as written |
| 2. The folder, trust | The red text, word for word as the guide, with `agora node trust --from-hub` and **Copy**. Settings is the gear at the top right; **This device** > **Name and fingerprint** shows "Not trusted yet" and the fingerprint. `agora node trust --from-hub` listed "Chrome · macOS (web-…)" with the same fingerprint; `y` → "Trusted Chrome · macOS (…) on this machine." The folder chosen again: the agents. | as written |
| 3. The agent | **Installed**: Shell. **Not installed**: Antigravity, Claude Code, Codex, opencode, WrongStack (two). Claude Code is installed on this Mac, but not on the run's short `PATH`; the guide's first troubleshooting row covers that case. No **Untested** group (no such program here). **How it acts** was not offered, neither for Shell nor for the fake agent: it appears only for a kind that has such a setting, and the guide reads as if every agent had it. Start opened the agent's tab: "shell · sky Idle ersins-macbook-air proj main". | one line unclear |
| While it runs | The agent is on the left under its machine. Its `...` is "Actions for shell · sky" → **Close agent** → "Close shell · sky? Ends this agent. Its conversation stays in the closed list until you remove it." → in **Closed**. `agora agent kinds`, `agent start shell --cwd`, `agent list`, `agent stop` as the guide says. | as written |

## The task board

| Step | What happened | Verdict |
| --- | --- | --- |
| 1. Ask for tasks | The agent made three tasks with `task_create`. | as written |
| 2. Open the board | **Projects** in the right rail lists "proj · One machine · 3 tasks"; the project opens on **Tasks** with Added / Newest / A–Z, Column / Agent, "Filter by title, agent or machine", **Backlog** (3, each with **Give to an agent**), **Doing** "Nothing in progress.", **Done** "Nothing finished yet." (The Projects button toggles: pressed again, the panel closes.) | as written |
| 3. Give a task | **Give to an agent** lists **Start Helper for this task**, the running agent and **Start a new agent for this task**; "Give this task to fake-acp · amber?" names Task, Agent, Kind, Machine and Project; **Give the task** → "Sent to fake-acp · amber." The card moved to **Doing** with the agent. **Start a new agent for this task** opens the start window "For the task "…" of proj" but with **no folder chosen**: the project's folder has to be picked again under Known folders; then the same confirmation for the new agent. | as written; one gap |
| 4. Finish | `task_complete` → the card in **Done** with the agent, machine and branch. | as written |
| Review | On the project once it was on two machines (below): `agora hub task-review enable PROJECT_ID` said "Review will be used for the shared board of …"; the **Review** column appeared; **Read report** opens the agent's summary and references in the card, with **Return to Backlog** and **Accept**; Accept → **Done**. But the guide says the id is "the **Project identity** the start window shows for the folder, such as `id:b7cd6c7e-...`": the start window shows it only for a folder with a shared project identity, and for this git project it is `#c2f32f13…`, found only through an agent's `workspace_status`. | works; the guide points to the wrong place |

## Add a machine

| Step | What happened | Verdict |
| --- | --- | --- |
| 1. Listen on the network | Skipped (no Local Network permission). `agora pair open` says, as the guide quotes, that the hub listens on this computer only, lists the addresses, and that "Another Agora on this same computer can join now: run `agora join 127.0.0.1:7443` there." | not tried |
| 2. Open the hub | **Machines** at the top right ("My machines") > **Add a machine** > **Allow a new machine to join** → "Open for new machines. It closes in 9 min. On the new machine, run agora join with this computer's address." The window does not say that this hub listens on loopback only (the terminal's `pair open` does), so on a hub set up with the default `n` a person who uses the window is not told that no other machine can reach it. | as written; one gap |
| 3. `agora join` | On the new home after the installer: `agora join` → "This Mac did not let `agora` look for a hub on the local network (macOS answers every search with "no route"). Allow `agora` in System Settings > Privacy & Security > Local Network, … Or give the hub's address: …": right for this Mac. `agora join 127.0.0.1:7443 --id mac2` → "Number 170-141. Approve this machine on the hub …". | as written |
| 4. Approve | The window: the alert "A new machine wants to join" (Later / **Review**) and the card with Name, System, Address, Number → **Numbers match…** → "Do the two numbers match exactly?" → **Yes, the numbers match**. The new machine: "Joined. This machine is "mac2". …", "Start this machine with `agora` …", then the browser to trust (`y` → trusted). | as written |
| 5. Start it | `agora` → "Bring agents back by themselves after a restart? [Y/n]", then "Saved. It applies from the next time Agora starts on this machine: a node running now keeps what it started with until `agora down`." although no node ran yet, then "Starting the node…" and "The hub's panel is open at http://127.0.0.1:7480/ on this machine. … Sign in with a code from "agora hub login" on the hub machine, as from any browser. Press Ctrl+C to close it." No login question, as the guide says. mac2 appears Online in **My machines**; the **+** next to its name started an agent there without asking for trust again. | works; two lines read oddly |
| Same name | Joined without `--id` from a second home, so under the hub machine's own name: the terminal asks "A machine named "ersins-macbook-air" has already joined. Replace it? The old one loses its access. [y/N]"; the window, after **Yes, the numbers match**, shows **Replace the existing machine** with the same warning. Answered yes once in the terminal: the hub machine's own node lost its access, as warned. | as written |

## Problems and suggestions

1. **Tasks shown twice once the project is on two machines** (product; sent to agent-113). The three tasks were made while the project
   was on one machine (ids `t-1796327857932000` …). Once an agent ran in a clone of it on mac2, the agents' `task_list` (on both
   machines) showed the open tasks again as `t-1` and `t-2` on the shared board, and the window's board then held both sets: "Document
   --verbose" twice in Backlog and "Print each step under --verbose" twice in Doing. After `t-1` was reported and accepted through
   Review, its old copy stayed in Doing. The panel counted "5 tasks" for three.
2. **board.md, "Review before Done"**: the project identity is not shown by the start window for an ordinary git project (only with a
   shared project identity); the example `id:b7cd6c7e-...` is that other form. The guide should say where to read it (an agent's
   `workspace_status` gives it; `agora hub user projects` lists the folders without it, and `agora project init` makes a shared identity rather than showing the current one).
3. **add-an-agent.md, step 3**: say that **How it acts** appears for agents that have such a setting (not for Shell).
4. **The start window for a task** could choose the project's folder by itself ("For the task … of proj" opens with no folder).
5. **The window's "Allow a new machine to join"** could say, as `agora pair open` does, when the hub listens on this computer only.
6. **The first `agora` on a joined machine** says the resume answer "applies from the next time Agora starts", before it starts the node
   for the first time; and the guide's step 5 could say that the window opened there asks for a code from `agora hub login` on the
   hub's machine.
