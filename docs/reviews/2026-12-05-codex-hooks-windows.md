# Codex command hooks on Windows without an account (t-2450)

On WHITE, Windows 11 Pro build 26300, Codex CLI 0.174.0 ran an inline, PowerShell-quoted hook through ConPTY and called the real
Agora 0.3.56 binary. A disposable named-pipe receiver got its `agora/report_state` request with the session ID. This is a
probe of the Windows counterpart to [the Linux run](2026-12-04-codex-hooks-real-login.md). Agora currently skips hook command
injection on Windows.

## Setup

- The native Codex x64 executable was launched directly in a 140×50 ConPTY, with separate controls launched through PowerShell 7
  and CMD in the same ConPTY. The temporary launch environment held only Windows runtime variables, scratch paths and fixture
  values. Each case had an empty `CODEX_HOME` and an isolated working folder. The trust-repeat control kept its scratch config.
- A custom `model_providers.probe` used `wire_api = "responses"`, `env_key = "CODEX_PROBE_KEY"` with a fixture-only value, and
  `base_url = "http://127.0.0.1:<ephemeral port>/v1"`. The local listener recorded `POST /v1/responses` and replied with one SSE
  `response.completed` event (response ID `resp_probe`, status `completed`) followed by `[DONE]`. No account or real model was
  used. The scratch config marked only its own working folder trusted and set `check_for_update_on_startup = false` and
  `web_search = "disabled"`.
- The Agora executable was a byte-for-byte copy at `D:\Codebox\PROJECTS\Agora\.temp_files\t2450\Program O'Brien\agora.exe`.
  The isolated `AGORA_AGENT_SOCKET` and `AGORA_REPORT_TOKEN` pointed the report command at the fixture receiver on a unique
  local named pipe. It read one JSON-RPC line and returned `{"jsonrpc":"2.0","id":1,"result":{}}`. The running node's data and
  connections were outside the probe.

## Commands and observations

The working hook's command, before TOML encoding:

```powershell
& 'D:\Codebox\PROJECTS\Agora\.temp_files\t2450\Program O''Brien\agora.exe' agent report --state working --event 'UserPromptSubmit' --session-from 'session_id'
```

In the direct case the driver used Windows native argument encoding and passed this as one value after a separate `-c`. The
equivalent invocation from PowerShell 7, with `$codex` set to the absolute native Codex executable, is:

```powershell
$hook = "& 'D:\Codebox\PROJECTS\Agora\.temp_files\t2450\Program O''Brien\agora.exe' agent report --state working --event 'UserPromptSubmit' --session-from 'session_id'"
$value = ConvertTo-Json -Compress -InputObject $hook
$flag = 'hooks.UserPromptSubmit=[{hooks=[{type="command",command=' + $value + ',timeout=5}]}]'
& $codex -c $flag -a never -s read-only --no-alt-screen
```

The driver selected **Trust all and continue** in the scratch UI, then typed `Local fixture only.` and sent Enter separately.
The same report arrived with all six t-2321 event flags present (`UserPromptSubmit`, `PreToolUse`, `PermissionRequest`,
`PostToolUse`, `Stop`, `Interrupt`), each with `timeout=5`. The six-hook startup showed `6 hooks are new or changed.`
The receiver recorded:

```json
{"method":"agora/report_state","state":"working","session_id_present":true,"fixture_token":true}
```

| Case | Result |
| --- | --- |
| Direct Codex process in ConPTY, using the PowerShell call operator and doubling the path's apostrophe | Report reached the pipe with `session_id`. The command could also read hook stdin itself and run `--version`; its marker contained `Agora 0.3.56\|UserPromptSubmit\|Desktop\|True` (`Desktop` is Windows PowerShell, even with a PowerShell 7 launcher). |
| Existing POSIX quote form, using `'...\Program O'\''Brien\agora.exe' --version > hook-posix.txt` as the hook command | Codex displayed hook activity, but the version marker was absent. |
| CMD-style command string, using `"...\Program O'Brien\agora.exe" --version > hook-cmd.txt` as the hook command | Codex displayed hook activity, but the version marker was absent. |
| Inline TOML with the POSIX string as `command` and the working PowerShell marker command as `command_windows` | On Windows the override ran. It produced the same version, event, shell edition and session-ID marker. |
| Codex launched through PowerShell 7 using `& $codex` with each argument passed separately | The same version marker appeared. |
| Codex launched via `cmd.exe /d /s /c` by wrapping the direct Win32 command line unchanged | It exited 255 before the dialog. CMD interpreted the pipe inside the flag and printed `'ConvertFrom-Json' is not recognized as an internal or external command,` followed by `operable program or batch file.` |
| CMD directly invokes the Agora executable, without Codex | The standalone command below exited 0 with empty stdout and stderr. The report receiver got the session ID. |

In a separate Windows PowerShell parser control, the POSIX string produced `TerminatorExpectedAtEndOfString`. The CMD-style
string produced `UnexpectedToken: Unexpected token 'version' in expression or statement.`

For the standalone CMD control the driver passed this raw command line to CreateProcess and sent
`{"session_id":"fixture-session"}` on stdin:

```text
C:\Windows\System32\cmd.exe /d /s /c ""D:\Codebox\PROJECTS\Agora\.temp_files\t2450\Program O'Brien\agora.exe" agent report --state working --event UserPromptSubmit --session-from session_id"
```

The Windows runner in [Codex 0.174.0](https://github.com/openai/codex/releases/tag/rust-v0.174.0) selects PowerShell when it
finds it, with CMD as a fallback. Those are different hook interpreters. Starting Codex from a CMD prompt is a separate
quoting problem. The [tagged shell discovery](https://github.com/openai/codex/blob/rust-v0.174.0/codex-rs/shell-command/src/shell_detect.rs)
and [tagged command runner](https://github.com/openai/codex/blob/rust-v0.174.0/codex-rs/hooks/src/engine/command_runner.rs)
show these two execution paths. The [hook guide](https://learn.chatgpt.com/docs/hooks) documents the Windows override.

## Review and trust

With one new hook the screen showed `Hooks need review` and `1 hook is new or changed.` The list showed
`UserPromptSubmit  1  0  1` under Installed, Active and Review. Its details showed
`Source    Session flags - C:\<session-flags>\config.toml`, the full command up to the view's display limit, `Mode    Sync`,
`Timeout   5s` and `Trust     New hook - review required`. Selecting **Trust all and continue** wrote a content hash below
`[hooks.state.'C:\<session-flags>\config.toml:user_prompt_submit:0:0']` in the scratch config. A restart with the same flag
and saved entry showed the composer without a review dialog, and the marker ran a second time.

## Proposed implementation

Enable the `codex_config_flags` format separately from the supervisor's POSIX-only gate. For an unconfined Windows launch,
generate the PowerShell command with `&`, a single-quoted absolute path with apostrophes doubled, and the same report arguments.
Serialize it as a TOML string inside a single `-c` value and pass it directly to the PTY child. Keep the command stable across
agents and read the socket and token from the existing environment. Leave hook approval to Codex's own review screen.

Keep the current gate on other hook formats and confined Windows launches. Validate Codex's CMD fallback separately if it is in
scope for rollout. The CMD control above proves the Agora command under CMD, while the Codex hook runs were on the PowerShell
path. This run exercised `UserPromptSubmit` delivery and six-event config acceptance. It did not trigger a real permission
request, a tool call, or a provider-backed turn.
