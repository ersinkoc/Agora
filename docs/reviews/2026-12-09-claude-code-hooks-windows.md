# Claude Code's hooks on Windows, without an account (t-5183)

On 2026-12-09, on WHITE (Windows 11 Pro build 26300), Claude Code **2.1.340** (the native build in `~/.local/bin`) ran its command
hooks in **Git Bash**. This is the Windows counterpart of [the macOS note](2026-11-30-claude-code-hooks-macos.md). It is how the node
now gives an unconfined Claude Code agent its hooks on Windows (ADR-0118, decision 9).

## Setup

- No account: a scratch `CLAUDE_CONFIG_DIR` below `.temp_files/t5183/`, a fixture `ANTHROPIC_API_KEY`, and `ANTHROPIC_BASE_URL` set to
  a fake Messages endpoint on `127.0.0.1`. The person's own settings and login were not read: the config folder was the scratch one.
  `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`, `DISABLE_TELEMETRY` and `DISABLE_AUTOUPDATER` were set.
- The fake endpoint answered `count_tokens`, then streamed a `tool_use` of the Bash tool (`echo probe`), and after its
  `tool_result` streamed a text reply that ended the turn.
- `claude -p probe --settings <hooks.json> --allowedTools "Bash(echo:*)"` in a scratch git folder. The hooks file gave each of
  `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `Notification` (`permission_prompt`), `PostToolUse`, `Stop`
  and `SessionEnd` two command hooks:
  - a POSIX-quoted line, the same quoting the node writes. It ran a copy of the Agora 0.3.63 program from a folder named
    `Program O'Brien ü` (a space, an apostrophe and a non-ASCII letter), its path written with `/`, with `--version` into a file.
    It then wrote `$0`, `$BASH_VERSION` and `$MSYSTEM` into a second file, and its standard input into a third;
  - `echo %COMSPEC% $0 $PSVersionTable >> <file>`, which names the shell under cmd, bash and PowerShell alike.

## What ran

| Hook | Result |
|---|---|
| `SessionStart`, `UserPromptSubmit`, `PreToolUse` (Bash), `PostToolUse`, `Stop`, `SessionEnd` | All ran. `$0` = `/usr/bin/bash`, bash 5.3.15, `MSYSTEM=UCRT64`: Git for Windows' bash (`C:\Program Files\Git\usr\bin\bash.exe`). The second hook printed `%COMSPEC% /usr/bin/bash`: not cmd, not PowerShell. |
| The program in `Program O'Brien ü` | Printed `Agora 0.3.63` for every event: the POSIX quoting (`'…O'\''Brien ü/agora.exe'`) and the `/` path held. |
| Standard input | One JSON object per event with `session_id`, `transcript_path`, `cwd` and `hook_event_name`, as on macOS. So `[hooks] session = "session_id"` holds. |
| `PermissionRequest`, `Notification` | Not run here: `-p` with the tool allowed asks no question. They are covered by the run through the node below. |

Two controls:
- **A hook with `"shell": "powershell"`.** Claude Code 2.1.340 has this per-hook field; its messages say a command hook uses bash
  otherwise. Such a hook ran `& '…O''Brien ü/agora.exe' --version` in PowerShell 7 (`PSEdition` `Core`).
- **`CLAUDE_CODE_GIT_BASH_PATH` set to a missing file.** Claude Code said nothing, fell back to its own detection, and ran the hooks
  in the same Git Bash. The node is stricter: a set override that is not an absolute path to an existing `bash`/`sh` gives no shell
  (`status_line_shell`), so that agent gets no hooks and no status line. The node only gives up a report; it never guesses the shell.
- **The person's PowerShell choices.** With `CLAUDE_CODE_USE_POWERSHELL_TOOL=1`, with `"defaultShell": "powershell"` in the
  settings, and with both, the hooks still ran in the same Git Bash. These choose the shell of Claude Code's own tool, not of a hook.

## What the node does now

- `claude-code.toml` (2026.12.09.2, engine 26) says `[hooks] windows_shell = "git_bash"`. On Windows the node writes the hooks file
  only when it finds Git Bash the way it does for the status line: `[status_line] windows_bash_env` (`CLAUDE_CODE_GIT_BASH_PATH`),
  then `C:\Program Files\Git\bin\bash.exe` and the x86 folder, then beside `git.exe` on `PATH`. One settings file holds both, quoted
  for one shell.
- Each command keeps the POSIX quoting. The node's program is written with `/` and without `\\?\` (a `\\?\UNC\` share as `//share`),
  as the status line already does (t-823).
- **No Git Bash: no hooks.** The status line falls back to PowerShell there, but a hook does not get that fallback. A PowerShell form would need
  `"shell": "powershell"`. A Claude Code too old to know that field would run the PowerShell text in bash, which is worse than no
  hooks. It is a possible later step, gated on a checked minimum version. Until then the screen rules alone tell such an agent's
  state, as before.
- **Confined agents stay as they are: no hooks file.** On Windows the node has no grant that opens one exact file it wrote below
  its own folders to a confined agent (`NODE_FILE_GRANT_WHEN_CONFINED` is false). Linux uses Landlock for this and macOS the Seatbelt
  profile; Windows would need an entry for the agent's SID on the file, recorded in the confinement ledger like ADR-0134's account
  folder. That is its own design and was not tried here. The screen keeps telling a confined agent's state.
- Other kinds are unchanged. Codex keeps its PowerShell arguments (t-2569). A kind with a hooks file and no `windows_shell` still gets
  none on Windows.

## Run through the node

The change was built from WHITE's folder (`agora` debug). A scratch node ran with its own `AGORA_HOME` and no hub, beside the fake
endpoint, and started one `claude-code` agent in a scratch project. The live node was not touched. Its environment held only these
fixtures:
- `ANTHROPIC_AUTH_TOKEN`. `ANTHROPIC_API_KEY` is one of the kind's declared login variables, so the node keeps it out of an agent
  that has an account chosen. That is ADR-0084, as designed.
- `ANTHROPIC_BASE_URL`, and a scratch `CLAUDE_CONFIG_DIR` with `permissions.defaultMode = "default"`, so a question is asked.

The scratch copy of the manifest added only `--debug-file` to the launch, so Claude Code logged each hook it ran. The node wrote
`<data>/hooks/agent-3.json` with all seven events in the Git Bash form, its program as
`'D:/…/run/bin/agora.exe' agent report --state … --event '…' --session-from 'session_id'`.

Driven through `agora terminal attach` in a ConPTY, as a person types: the prompt `probe`, then Enter on the permission question
about 15 s later. The fake model asked for `touch probe.txt`; after the approval the file was made and the turn ended.

| Time (local) | Claude Code's debug log: hook (all through Git Bash, status 0, 160–300 ms each) | The node's state for the agent |
|---|---|---|
| 14:26:00.2 | `SessionStart:startup` → `--state idle --event 'SessionStart'` | idle (14:26:00.1); its session id is taken |
| 14:26:11.6 | `UserPromptSubmit` → `working` | working at 11.7 |
| 14:26:11.8 | `PreToolUse:Bash` → `working` | (working) |
| 14:26:12.0 | `PermissionRequest:Bash` → `blocked` | blocked at 12.1 |
| 14:26:18.2 | `Notification:permission_prompt` → `blocked`, 6.2 s after the question, as on macOS | (blocked) |
| 14:26:27.9 | `PostToolUse:Bash` → `working`, after the approval | working at 28.0 |
| 14:26:28.1 | `Stop` → `idle` | idle at 28.2 |

So each of the seven names in `claude-code.toml` ran the node's report command in Git Bash. Where a hook changed the state, the
node's state followed within 0.2 s. `PreToolUse` and `Notification` repeated a state the agent already had, so the node shows no
change for them. Each hook took 160–300 ms in Claude Code's own log with this debug build of `agora`, and Claude Code waits for it:
`PreToolUse` and `PostToolUse` add that to every tool call.

The hook's cost on its own was measured with a release `agora` too. The script ran Git Bash's `bash -c <report command>` with the
event's JSON on stdin, against a scratch node's socket, 30 times each:
- release `agora`: median 101–111 ms (min 63, p90 199–225);
- debug `agora`: median 105 ms;
- `bash -c true` alone: median 50 ms (p90 77).

About half the cost is Git Bash's own start, and the build barely matters. The 160–300 ms in Claude Code's log includes its own
spawn and wait on a busy machine.

Two things the node's own checks did not take on this screen, both outside this change:
- The node's prompt check refused `agora agent prompt` with "still starting" (`--force` too). Its `input_box` did not match
  2.1.340's screen through Windows' terminal: the rule and the `❯` row came out on one line. The prompt was typed through the
  terminal instead.
- Before the box, Claude Code showed two first-run questions in a fresh config folder: whether to allow the parent checkout's
  `CLAUDE.md` imports (the scratch project sat inside the Agora checkout), and whether to make auto mode the default.

## Without a shell (t-19338)

On 2027-01-01, on WHITE, with Claude Code **2.1.358** and the setup above (a scratch home, a fixture key, a fake endpoint on
`127.0.0.1`), each of `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse` and `Stop` had two command hooks: one shell line,
and one with the program as `command` and its words as `args`. Each wrote the name of its parent process and its words.

- The shell line's parent was `bash.exe`. The other's was Claude Code itself.
- One word, `O'Brien ü $HOME %COMSPEC% "q" a\b`, arrived unchanged through `args` in all five events.
- Claude Code's changelog names 2.1.139 as the first version with `args`. No version before 2.1.358 was run.
- What the program's file says of itself, read without starting it: `ProductName` "Claude Code" and `FileVersion` 2.1.358.0, the same in
  the file's fixed version; 2.1.356 and 2.1.357 say the same with their own numbers. The desktop app's `claude.exe` is another product,
  "Claude" 20.12914.0.

The report command, measured on its own (200 runs, a release build, a machine in use by other programs): 118 ms with the shell, 70 ms
without it (medians). So the node gives the reports of a turn without a shell to a Claude Code of 2.1.358 or later
(`[hooks] windows_direct`).
