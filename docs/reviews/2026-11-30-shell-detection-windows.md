# Shell detection on Windows (M8.7, ADR-0094)

On 2026-11-30 WHITE (Windows 11 Pro 10.0.26300) ran each installed program whose kind has `[process] names` by hand in a plain
Shell agent (mesh task t-392, after [Linux](2026-11-30-shell-detection-linux.md) and [macOS](2026-11-30-shell-detection-macos.md)).
The node was a release build of `main` at 93426ee6 (it carries ae4a080b, a second program in the same Shell read again, and the
WrongStack 1.7 rules of 52dc1d60), in a scratch home of its own with its own hub on 127.0.0.1:7455, started outside the agent
session's kill-on-close job; WHITE's own node and agents were not touched. The built-in Shell on Windows is `cmd.exe`. Each program
was typed into the Shell's terminal in the window (`agora terminal attach` needs an interactive terminal), and what the window
showed was read from its header: the agent's name, its state and the "<Kind> in Shell" chip. Only tools already installed and signed
in on the machine were used; no prompt was sent to any of them, and no folder-trust question was answered with yes, so nothing was
added to the tools' own configuration (the Shell ran in a scratch git folder; the one idle check ran in a folder Claude Code already
trusts).

| Program typed, in order | Marked as (chip) | State while it ran | When it ended |
|---|---|---|---|
| `claude` (Claude Code 2.1.332), first in its Shell | `claude-code` ("Claude Code in Shell") | Needs you: its folder-trust question | "No, exit": mark gone, Unknown |
| `claude` again in the same Shell | `claude-code` | Needs you within 1 s (the same question): read again | "No, exit": mark gone |
| `codex` (a `codex.exe` shim), third in the same Shell | `codex` ("Codex in Shell") | Needs you (its folder-trust question), then Idle after one Ctrl-C (its own screen behind it) | second Ctrl-C: mark gone, Unknown |
| `wstack` (WrongStack 1.7.31), fourth | `wrongstack` ("WrongStack in Shell") | Unknown for about 10 s while it starts, then Needs you at "Continue anyway? [Y/n/q]" | `q`: mark gone |
| `wrongstack` (a `.cmd` shim), fifth | `wrongstack` | Needs you at the same question after 2 s | `q`: mark gone |
| `claude` in a second Shell in a folder it trusts | `claude-code` | Idle at its prompt within 1 s | `/exit`: mark gone, Unknown |

All pass. Windows' own spellings work: `codex` is listed in its manifest without `.exe` and is a `codex.exe` shim here, and
`wrongstack` is a `.cmd` shim (run by `cmd.exe`); both were marked, as `claude.exe` was. A program after another in the same Shell
was read every time (ae4a080b), up to the fifth.

Not checked: a working state (it needs a prompt sent to a real agent, which this check avoids), and WrongStack past its first
question (it would use the machine's own WrongStack setup).
