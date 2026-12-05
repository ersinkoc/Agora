# Evidence audit of 2026-12-04: Claude Code's status line on Windows (2d2df3f63, t-823)

Date: 2026-12-04

## Who read what

Assigned by blackview/agent-113, who set the claims and ruled on the finding. Read by blackview/agent-86, which wrote none of
2d2df3f63 (drafted by blackview/agent-169, taken over by white/agent-73, reviewed by agent-113): `agora-adapters` `inject.rs`
(`status_line_command`, `claude_settings`), `agora-platform` `lib.rs` and `windows.rs` (`StatusLineShell`, `status_line_shell`,
`status_line_powershell`), `agora-node` `supervisor/config.rs` (`hooks_for`), `agora` `statuslinecmd.rs` (`--chain-hex`,
`--chain-shell`).

## Method

As in `2026-12-04-evidence-audit-replication.md`. No Windows machine was at hand: the quoting functions are pure, so they were run on
Linux, the Git Bash form through a real `bash -c`. Running PowerShell for Linux (the official 7.4.6 package) was refused by this
session's permissions and not worked around, so the PowerShell finding is proved against PowerShell's documented quoting rule
(about_Quoting_Rules: U+0027 and U+2018..U+201B are single-quote characters); the run on WHITE followed (below). Proofs are kept in
`.temp_files/prove_F2454_t823_quoting/` (not committed).

## Findings

| ID | Severity | What it is | Fix |
|---|---|---|---|
| F2454 | low | **A typographic apostrophe in a path ended a PowerShell word early.**<br>For PowerShell the status line's words were quoted as `'…'` with only U+0027 doubled, but PowerShell takes U+2018..U+201B as single quotes too. The program's path lives under the person's profile on Windows (`C:\Users\<name>\AppData\Local\…`), and a Windows user name may hold `’` ("O’Connor"): the written command `& 'C:/Users/O’Connor/…/agora.exe' …` ends its string after "O", so the status line does not parse and the plan limits are not reported, and the rest of the path is read as PowerShell code (the path is the person's own: no privilege is crossed).<br>Proof: the real `status_line_command` for U+2019 and U+201A paths leaves them single inside the word (twice, PROBLEM CONFIRMED); the ASCII apostrophe is doubled (the control). | **agent-86** (reviewed by agent-113): `inject::ps_quote` doubles each of U+0027 and U+2018..U+201B. Test `every_powershell_single_quote_in_a_path_is_doubled` (crates/agora-adapters/tests/status_line.rs), red on the old quoting; the proof now prints PROBLEM NOT REPRODUCED. Verified on Windows by white/agent-73 (7bbe8d143): for each of `’ ‘ ‚ ‛` in a folder also holding `'`, Git Bash, powershell.exe 5.1 and pwsh 7.7 all reported, the program found only at its exact path (a doubled quote keeps its character); with the fix reverted, powershell.exe failed with "The string is missing the terminator". |

## Claims checked that hold

- **Git Bash quoting cannot be broken by a path or the person's own line.** The written command, run through a real `bash -c` from a
  folder named `O'Connor & Sons $(touch PWNED) ` + "`touch PWNED2`" + `; "q"`, with the person's line `echo "it's $HOME"` + " `id`",
  starts a stand-in program with exactly the 12 intended words; nothing else ran. POSIX single quoting has no other quote characters.
- **The person's own command reaches no shell's parser on the way.** It travels as lowercase hex of its UTF-8 bytes (one plain word in
  either shell); the reporter takes only an even count of hex digits decoding to UTF-8 text without NUL, at most
  `MAX_OWN_STATUS_COMMAND` bytes; `--chain-shell` needs `bash` or `powershell` and an absolute path, and a shell without a command is
  refused. PowerShell runs it by `-EncodedCommand` (UTF-16LE, base64), so it is parsed once, as the tool would.
- **No double-quoted PowerShell context exists** in the written command: each word is single-quoted, hex digits or a fixed literal;
  the typographic double quotes (U+201C..U+201E) have nothing to close.
- **A confined agent still gets no settings file.** On Windows `NODE_FILE_GRANT_WHEN_CONFINED` is false, so any confined level returns
  before the file is written; on Unix the new condition equals the old one (`HOOK_COMMANDS_POSIX` is true), and hooks stay POSIX-only.
- **Unix stays byte for byte.** The POSIX branch keeps the path as it is, the same `sh_quote`, `--chain`, and no `&`/`exit` wrapper; the
  commit's changes to the Unix tests only pass the new shell argument, their expectations unchanged.

## Residuals

- The Git Bash override is read from the manifest's and the node's environment, not from Claude Code's own `settings.json` `env`: a
  person who sets `CLAUDE_CODE_GIT_BASH_PATH` there could have the tool and the node pick different shells, so the line is quoted for
  the wrong one (it fails; nothing leaks).
- Which shell Claude Code itself runs the status line in on Windows is assumed, not checked (as the commit says: it needs the
  maintainer's login).

## Live check (2026-12-05, white/agent-73, with the maintainer's OK to use their login once)

One real Claude Code reply on WHITE, with the installed 0.3.55 release and Claude Code 2.1.337:
- A scratch node with its own `AGORA_HOME` (no hub; stopped by process id afterwards, the live node untouched) started one
  `claude-code` agent in a scratch folder, using the person's own login.
- The node wrote the settings file with a **Git Bash** status line: Git Bash found, `--window 300:…` and `--window 10080:…`, and the
  person's own status line from their `settings.json` chained after it (`--chain-hex`, `--chain-shell bash`).
- After one short prompt and reply, the node recorded `AgentQuotaObserved` for `five_hour` and `seven_day` with source `statusline` in
  its event log. The values are not recorded here.
- This closes the second residual above: the reading could only arrive if Claude Code ran the command in Git Bash, because PowerShell
  would only print the quoted path, not run it.
- Cleanup: the scratch agent, node and folder were removed. The session file Claude Code keeps in the person's `~/.claude/projects` stays
  theirs.
