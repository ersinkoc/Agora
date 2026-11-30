# Windows confinement with real agents (M2.3, ADR-0050)

Date: 2026-12-01

Machine: WHITE, Windows 11 Pro 10.0.26300. Release build of `main` at c16a873 (0.3.48); the last check used bf7c7f2c. Mesh task t-394,
after [the 2026-11-21 measurement](2026-11-21-windows-confinement-m23.md), which used probe programs only. The question: which shipped
kinds start and work confined with the tools installed on this machine as they are (no new accounts), what it costs, and whether
confinement can be on by default.

**Result: it does not hold.** No shipped real agent kind works confined on Windows. The Shell kind (`cmd`) and git do. Confinement stays
off by default; the proposal is in [What this means](#what-this-means).

## Setup

- A scratch home of its own (hub and node on 127.0.0.1, a copy of `agora.exe` inside the run folder), started outside the agent
  session's kill-on-close job so the holder runs. `AGORA_WINDOWS_CONFINEMENT=1` was set only in that start command. WHITE's own node,
  its holder and its agents were not touched.
- The project: a fresh git repository on `D:` whose ACL was cut to the user, SYSTEM and Administrators (inheritance removed). The
  folders above it carried another tool's sandbox entries, which were removed from this folder.
- Tools as installed: Claude Code 2.1.333 (`~\.local\bin\claude.exe`, one Bun-built file), Codex 0.172.0 (`~\.bun\bin\codex.exe`,
  a Bun shim for `codex.js`), WrongStack 1.7.31 (`~\.wrongstack\bin\wstack.exe`, Bun-built), opencode 2.4.2, Node 26.13.0,
  Bun 1.4.5, Git for Windows.
- Agents were started with `agora agent start`. No prompt was sent to any real agent, and no folder-trust question was answered.
  What a confined program can do was checked from a confined Shell running a `.cmd` file that wrote each result to a file in the project.
- The permissions of the tools' folders were saved (`icacls /save`) before and compared after.

## The switch alone changes nothing

With the switch on and the policy `sandbox = off`, a Shell started in 0.5 s, ran at Medium integrity, and was kept by the holder (its
`cmd.exe` is the holder's child). An agent gets an identity, and so the node rather than the holder, only when its level is not `off`
(`inject`, `adopt_held`).

## Real kinds

Time from `agora agent start` to its return, then to the first state it reached (at most 60 s).

| Kind | Not confined | Confined, nothing listed | Confined, program folders in `sandbox.read` |
|---|---|---|---|
| Shell (`cmd`) | 0.5 s, runs | 0.8–4.9 s, runs (Low integrity) | — |
| claude-code | 0.9 s; Needs you (its folder question) after 3.0 s | 0.9 s; **Unknown for 60 s**, nothing drawn | 1.5 s; the same |
| codex | 0.4 s; Idle after 0.9 s | 0.8 s; **ended after 1.1 s** | 0.7 s; ended after 1.3 s |
| wrongstack | 0.5 s; Idle after 13.4 s | 1.0 s; **ended after 1.6 s** | 1.0 s; ended after 1.6 s |
| opencode-acp (structured) | — | refused before start: `agent.sandbox_unavailable` | — |

The program folders listed were `~\.local\bin`, `~\.wrongstack\bin`, `~\.bun\bin` and `~\.bun\install\global\node_modules\@openai`
(9, 21, 31 and 50 files). A stop took 0.1–0.3 s either way. An ended agent's view says "Finished" and keeps no screen, so the reason is
not shown; the probes below give it.

## Probes in a confined Shell

| Probe | Not confined | Confined |
|---|---|---|
| Token | Medium | Low (S-1-16-4096) |
| `git status` | works | works; warns that `~\.config\git\ignore` is unreadable (the known case) |
| Git Bash (`C:\Program Files\Git\bin\bash.exe -c`) | works | `NtCreateDirectoryObject(\BaseNamedObjects\msys-2.0S5-…): 0xC0000022`, unchanged |
| Node 26.13, `spawnSync` with piped stdio | works | `EPERM`; `ignore` and `inherit` work: the libuv fix is not in this Node |
| Bun 1.4.5, `Bun.spawnSync` and `child_process` with pipes | works | **`EPERM` (`uv_spawn`)**; `ignore` and `inherit` work. Bun has the same cause |
| Windows PowerShell 5.1 (`powershell -Command`) | works | **does not start**: "Requested registry access is not allowed." |
| PowerShell 7 from the Store (`pwsh`) | works | not found (its alias in `WindowsApps` is not reachable) |
| `claude`, `codex`, `wstack`, `opencode` by name | each prints its version | not found: their folders under the profile cannot be listed |
| The same by full path, program folders listed | — | `claude --version` and `codex --version` work; `wstack` stops: it creates `~\.wrongstack\runtime` at start |
| `~\.claude.json`, `~\.claude` | — | access denied, not visible |

## What breaks, per kind

- **Claude Code:** its files `~\.claude` and `~\.claude.json` are closed, and it never draws its first screen. With them opened it
  would still have no shell tool (Git Bash) and could not start a tool or an MCP server on pipes (Bun, like Node, fails with `EPERM`).
- **Codex:** started by bare name, its folder is not granted (the node grants a program's folder only when the manifest names it by
  path), and with the folder listed it still ends at once. Its home `~\.codex` was not opened (below); the 2026-11-11 run found it
  refused with `label_failed` (lan-test-findings L23).
- **WrongStack:** needs its home `~\.wrongstack` to write `runtime` at start; Bun-built, so the same pipe limit.
- **Structured (ACP and adapter) kinds:** refused before start, as documented (#897).
- **Any agent whose tools use Windows PowerShell 5.1** cannot run them; PowerShell 7 from the Store cannot be reached.

Not measured: the tools' own home folders opened (`~\.claude`, `~\.codex`, `~\.wrongstack` in `sandbox.write` relabels the folders that
hold their logins; left for the owner to decide), a prompt to a real agent, and `worktree-offline` (macOS only).

## Cost

Small project (five files): a confined start is 0.3–1 s slower than an unconfined one, and the first confined Shell of a node took
4.9 s. The listed program folders added about 0.6 s at claude-code's start. The 2026-11-11 and recipes figures for large folders stand.

## What it leaves behind

- An agent that ends, or is stopped, takes back its entries, labels and ledger.
- **An agent still running when the node stops keeps its entries until the next node start** (`agora down` ends it with the node;
  recovery runs at the next start). Measured: the confined Shell's write entry on the project and its traversal entries up both
  drives and the temp folder stayed after `agora down --agents` and were removed by the next start.
- **That ledger was then never dropped**, and every node start on the machine walked it again: it lists `System32`, a read grant left
  out at the start, and recovery asked to remove that entry, was refused, and kept the ledger. Fixed in bf7c7f2c (recovery takes
  back only an entry that is there, as an agent's own stop does); checked: the next node start with the fix removed it.
- **Taking a listed folder's entry back re-derives the inherited entries below it.** One file in `~\.wrongstack\bin` (an old backup)
  carried inherited entries its folder no longer had (another tool's sandbox group with Modify, three unknown SIDs, an app-container
  SID); after the run it has its folder's entries only. Restoring it needs a privilege an unelevated session lacks, and any change to the
  folder's permissions would drop them too. Two folders also changed their "auto-inherited" flag. Nothing else in the saved folders
  changed.
- The user's temp folder holds entries for five unknown SIDs with Modify, from runs before this one, with no ledger; they name no
  live identity.

## What this means

The switch stays off. Turning it on would change nothing for a node with the default policy, but a node set to `worktree` would start
the real kinds confined, and they would sit in Unknown or end at once with no reason shown, where today they are refused before start
with one. It can be turned on when:

1. Node and Bun carry the libuv pipe fix (ADR-0105, libuv/libuv#5464), so Node- and Bun-built agents can start their tools;
2. Claude Code's shell tool can run (msys under a Low token, or another shell);
3. the node grants a program named by bare name its folder (resolved through `PATH`), and the owner can open a tool's home without
   `label_failed`;
4. Windows PowerShell 5.1 starts confined (its registry reads), or the docs say it does not.

Until then the Shell kind is the only one that works confined on Windows.
