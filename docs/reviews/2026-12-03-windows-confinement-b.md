# Windows confinement: the token without the logon SID, measured (t-817, option (b)), 2026-12-03

ADR-0050 Amendment C put `RESTRICTED` (`S-1-5-12`) in place of the logon SID in a confined agent's restricting list, to close T100
(a confined agent could end the user's normally started processes). It was built in 06a622153 and reverted in 1c1d4914c: `HKCU`
grants `RESTRICTED` read, so the agent could read the user's whole registry hive. This note measures the candidates side by side, on
WHITE (Windows 11 Pro 10.0.26300), main at 1c1d4914c with a measurement-only switch that picked the candidate (not pushed).

## How

Every probe ran as a confined agent started by `agora_platform::spawn` (`AGORA_WINDOWS_CONFINEMENT=1`), with a write grant on its
own work folder only, Low integrity and its own agent SID, from a process outside any agent.

- **cmd:** `cmd /c echo` prints its marker.
- **PowerShell:** Windows PowerShell 5.1 (`-NoProfile`) prints its marker.
- **T100:** `OpenProcess(PROCESS_TERMINATE)` on `explorer.exe`, a normally started process whose DACL grants the logon SID
  `0x121411`. The handle is closed at once; nothing is ended.
- **HKCU:** `reg query` of `HKCU\Software`, `HKCU\Environment` and one `HKCU\Control Panel\International` value. The output went to
  nul; only "read" or "refused" was recorded. All three grant `NT AUTHORITY\RESTRICTED` ReadKey, and none grants the logon SID,
  Everyone or Users.
- **`Local\`:** `CreateEventW("Local\agora-t817-squat-<pid>")`, the way an agent could take a stop event's name before the node.

## Results

| Candidate | cmd | PowerShell 5.1 | T100 (end explorer) | HKCU reads (3 keys) | `Local\` name |
|---|---|---|---|---|---|
| The logon SID in the restricting list (main) | pass | **fail**: "The shell cannot be started. A failure occurred during initialization: Requested registry access is not allowed." | **fail**: `PROCESS_TERMINATE` granted | pass: refused ×3 | **fail**: created |
| `RESTRICTED` in its place (Amendment C as written; 06a622153, reverted) | pass | pass | pass: refused | **fail**: read ×3 | pass: refused (5) |
| (b) neither: the agent's own SID granted on `WinSta0` (`0xF037F`) and its `Default` desktop (`0xF01FF`) while it runs | pass | **fail**: the same error as main | pass: refused | pass: refused ×3 | pass: refused (5) |
| (b2) a private window station and desktop per agent | not buildable: `CreateWindowStationW` from a normal process in the interactive session fails with 5 (`ERROR_ACCESS_DENIED`), with or without a Low label in its descriptor | | | | |

## What follows

- (b) is no worse than main on any probe and better on two: it closes T100 and `Local\` and keeps `HKCU` closed. A private
  namespace is not needed, since `Local\` is refused already. Amendment C's fallback (a), the node's and holder's DACL without
  `PROCESS_TERMINATE` for the logon SID, is not needed for T100 under (b): no outside process opens.
- PowerShell 5.1 does not start confined, on main today nor under (b). It reads `HKCU` at start; `RESTRICTED` let it because it
  opened every `HKCU` key. Until a decision, a confined Shell uses `cmd` and says why. The person decides whether to grant the agent's
  SID read on the few keys PowerShell needs (it edits the user's `HKCU` ACLs; follow-ups).
- What (b) touches: one entry per running confined agent on the user's interactive `WinSta0` and `Default` desktop, taken back when
  the confinement ends. After the runs both DACLs held no agent SID. After a node crash an entry would stay until logoff, so the
  build records it in the confinement ledger and takes it back at the next start, as for folder grants. The masks measured here are
  the logon SID's own; the build narrows them (below).
- Masks (measured after this table, same machine): `cmd` starts under (b) with no window station or desktop entry at all, so it does
  not tell the masks; a program that loads user32 does (`node -e`, `git --version` and a message-window probe fail to start with
  none). The least they start with is `0x20060` on the station (`READ_CONTROL`, `WINSTA_ACCESSGLOBALATOMS`, `WINSTA_EXITWINDOWS`;
  dropping any one fails the start) and `0x81` on the desktop (`DESKTOP_READOBJECTS`, `DESKTOP_WRITEOBJECTS`); `0x83` adds
  `DESKTOP_CREATEWINDOW`, which a message-only window needs. The build uses `0x20060` and `0x83`: the clipboard is refused under it
  (it opened under `0xF037F`). Under it `cmd`, `node`, `git` and `python` start, and T100, the three `HKCU` reads and the `Local\`
  name are refused. Git's `sh`/`bash` fails under (b) as under the logon SID and `RESTRICTED` (msys's `\BaseNamedObjects`
  directory, 0xC0000022: the Low-integrity limit of ADR-0105). For reference, the session's `WinSta0` grants `RESTRICTED`
  `0xF037F` and AppContainers `0x20327`.
- `WINSTA_EXITWINDOWS` (measured again for the review): without it (`0x20020`) `node`, `git` and the message-window probe fail
  to start, `cmd` starts. It likely lets the agent log the user off (`ExitWindowsEx` with `EWX_LOGOFF` needs no privilege), which
  ends the node, the holder and the shell with the session: a T100 residual the logon SID had too. Not tried on a live session.
- The entries are added and taken back by reading the station's or desktop's DACL, changing it and writing it back. Agora's own
  starts and ends do that one at a time (the confinement ledger's lock), but another program that changes the same DACL at the same
  moment (the secondary logon service, `runas`) could have its change, or this one, overwritten. Not seen; recovery takes back an
  agent entry left behind, and a grant lost before the agent starts refuses the start (one lost later leaves the agent's new
  programs that load user32 unable to start).
- Not measured here: real agents under (b) (t-799).

Built as (b) with the ledger cleanup, these masks and tests for the three probes plus a user32 program starting, with a correction to
ADR-0050 Amendment C.
