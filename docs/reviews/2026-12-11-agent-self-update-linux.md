# Agents' own updaters from the window: the real run on Linux (ADR-0166, t-5518)

Date: 2026-12-11

Machine: gmktec-ubuntu, Linux 7.0.0-44-generic (x86_64), headless Chromium 1255 (playwright-core). A debug build of `main` at
5ef5f8f7b, with the hub's half of the first fix below. The real updaters of Claude Code, Codex, Antigravity and WrongStack ran, each from the vendor, through the
real path: the owner's window in Settings → Agents, the plan the machine made, the owner's device signature, the hub, the node.

**Result: each updater ran as planned and signed, and the window said how it ended. The run found two bugs, fixed in the same change with a guard.
The self-update list never showed on a real hub, and a machine offering many features lost some of them in the window. Five more
findings are in `docs/backlog/follow-ups.md`.** macOS and Windows: not run yet.

## How it was kept off this machine's own agents

- Everything ran inside one `bwrap`: `/` read-only, a cleared environment, and only the run's folder writable. That folder held the
  hub, the node, the browser profile, `HOME`, `TMPDIR` and `npm_config_prefix`. A write anywhere else failed with "Read-only file
  system" (checked first on `~/.cache`, `~/.wrongstack` and the global npm prefix).
- **Private installs:**
  - Claude Code 2.1.340 and Codex 0.176.0 with `npm install -g` into the run's own prefix, with npm 12.0.2 on Node 24.15.0, the
    only npm tried. npm 12 ran no install scripts, so Claude
    Code's `install.cjs` was run by hand to fetch its program.
  - Antigravity 1.5.29 from the vendor's tarball, its SHA-512 checked.
  - A copy of WrongStack 1.8.8 in the run's `~/.wrongstack/bin`.
  - Later, Claude Code's native 2.1.340 in the run's `~/.local/bin`.
  - `PATH` held only these and the system's folders.
- The private `~/.codex/config.toml` turned Codex's startup update check off. No key was ever sent to an agent.
- The machine's own `claude`, `codex`, `wstack` and `agy` were compared before and after, by SHA-256 of each program, version and
  Claude Code's kept versions: unchanged. No process of the run was left, and its folder was removed.

## What ran

Each row is one Check or Update in the window: the plan shown, then the device-signed run. "Version now" is the machine's probe; the
end is the window's words.

| Agent (install) | Action | Plan: program, words | End in the window | Time |
| --- | --- | --- | --- | --- |
| WrongStack (copy in `~/.wrongstack/bin`) | Check | `…/.wrongstack/bin/wstack`, `wstack update --check-only`, 1.8.8 | "Checked WrongStack. Version now: 1.8.8." The log: "You are on the latest version: v1.8.8" | 3 s |
| Claude Code (npm) | Check | refused at the plan: no `[update].check` in its manifest | "This agent cannot update itself on this machine." | — |
| Claude Code (npm, npm 12) | Update | `…/npm/bin/claude`, `claude update`, 2.1.340 | "The updater ended with an error." exit code 1. The log ends: "Couldn't update because the program for this platform wasn't downloaded." | 4 s |
| Codex (npm), one Codex agent running | Update | `…/npm/bin/codex`, `codex update`, 0.176.0; "One Codex agent is running on this machine." | "Agents of this kind are running. Stop them first, or choose to update even while they run." Nothing ran | 1 s |
| Codex, the same | Update, "Update even while they run" | as above | "Updated Codex from 0.176.0 to 0.177.1." The log: "Updating Codex via `npm install -g @openai/codex`…". The running agent kept running | 5 s |
| Antigravity (tarball) | Update | `…/agy/agy`, `agy update`, 1.5.29 | "Antigravity is up to date (1.5.29)." | 1 s |
| WrongStack | Update | `wstack update`, 1.8.8 | "WrongStack is up to date (1.8.8)." | 3 s |
| Claude Code (native, `~/.local/bin`) | Update | `…/.local/bin/claude`, `claude update`, 2.1.340 | "Updated Claude Code from 2.1.340 to 2.1.345." | 3 s |
| Claude Code (native) | Update again | 2.1.345 | "Claude Code is up to date (2.1.345)." | 1 s |

Codex's updater ran `npm install -g` and reached only the run's prefix, because the node passes its own environment on, as ADR-0166
says. On a machine whose global npm prefix is the person's, that is where it goes, as when they run `codex update` by hand.
Antigravity and WrongStack had no newer release, so their update paths did not have anything to install.

## Fixed in this change

- **The list never showed on a real hub.** The node offered `agent.self_update.v1` and the hub agreed on it, but the hub's published
  list for windows (`PUBLISHED_CAPABILITIES`, ADR-0132) did not hold it. So no window ever saw it, and Settings → Agents never
  offered "Update agents on this machine". The node's policy said `agents.self_update = on` and it changed nothing. The window's tests
  passed because the gallery's demo machine carries the word itself. This is the same class as t-6280's start grant.
- **The window kept only the first 16 words of a machine.** The hub publishes up to 32, sorted. A machine offering every published
  word lost `task.dispatch`, `prompt.startup`, `workspaces.v1`, `task.transfer.target.v1`, `team.leader_give.v1` and
  `team.move_on_quota.v1`, so it was taken for one that takes no tasks. It now keeps 32.
- **`github.gh_read.v1` was missing the same way** (ADR-0172, t-6009; agent-227 found it for its window step). The node offers it, and the
  GitHub tab's "Connect with <machine>'s GitHub login" would never have shown. It is published here too.
- **The guard**, `apps/web/src/net/publishedCapabilities.test.ts`, reads the protocol's words and the hub's published list from the
  Rust sources. Every word the window quotes must be published, read only from the hub's Welcome, or on a short "no machine offers it
  yet" list. It also checks that each published word the window reads survives the window's own reading. On the code before the fix
  it named both bugs.

## Findings left (follow-ups)

1. **One program, two rows.** Antigravity and WrongStack each showed twice (their terminal and chat kinds run the same program), and
   updating either updates both.
2. **"Check for update" is offered where there is no check.** Claude Code, Codex and Antigravity declare no `[update].check`. Check
   then ends with "This agent cannot update itself on this machine", which is wrong: Update works.
3. **A refused plan leaves no button.** The dialog shows the error with nothing to press; only Escape or a click outside closes it.
   **Fixed (t-6307):** a refused plan shows Close.
4. **An internal word in the refusal.** Under "Agents of this kind are running…" the dialog shows the detail word `agents` as a tag.
5. **Claude Code installed with npm 12 (12.0.2 here) breaks on its own update.** npm 12 runs no install scripts, so `claude update` (global
   method) fails, and afterwards `claude` cannot start. The window said only that the updater failed with exit code 1, and the next
   plan's "Version now" reads "not known". This is the vendor's and npm's, not Agora's. The native install updated cleanly.
   **Fixed (t-6307):** the node now refuses such an update at plan time, naming the package. The window gives the lasting fix first,
   `npm config set allow-scripts=<the list npm has now>,<package> --location=user` (then Update works from the window), and
   `npm install -g --allow-scripts=<package> <package>@latest` to update it once by hand. After any run, a program that no longer starts
   is said so. Checked again in the same jail with npm 12.0.2: a one-time `--allow-scripts` install does not carry over, and the next
   `claude update` breaks it again. With the package in npm's own `allow-scripts` setting (`npm config set … --location=user`, or
   `npm_config_allow_scripts`), `claude update` worked: 2.1.340 → 2.1.341.

Not answered by this run: whether Codex's `-c check_for_update_on_startup=false` keeps its startup update menu away (follow-ups,
t-6193). The private Codex had the setting in its config and showed its sign-in screen, not a menu.
