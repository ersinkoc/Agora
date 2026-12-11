# PowerShell 7 under Windows agent confinement (t-6237)

WHITE, Windows 11 Pro build 26300, 2026-12-11. The installed Agora v0.3.67 executable is the test target
(`v0.3.67`, `3b405a8fb43ef708266589495a3fc286aac45134`). Decision 3(c) in
[decisions.md](../backlog/decisions.md) makes the confined Shell switch conditional on PowerShell 7 starting.

## Measurement

The probe ran from a synthetic agent manifest in a disposable `AGORA_HOME` with a loopback hub and node.
The node used `sandbox = worktree` and `AGORA_WINDOWS_CONFINEMENT=1`. The D: fixture could not be labelled
for confinement, so the measured fixture ran in a fresh directory under Local AppData on C:. The agent
started `cmd.exe /d /c probe.cmd` in the fixture. `whoami /groups` recorded Low Mandatory Level
(`S-1-16-4096`). The batch redirected each probe's output and saved its exit code. The run did not change
the live node, machine policy, PowerShell installation or registry permissions. Both disposable nodes and
hubs were stopped after use.

Every PowerShell launch used `-NoLogo -NoProfile -NonInteractive -Command` with a literal output marker.
The published [PowerShell v7.7.0 Windows x64 ZIP](https://github.com/PowerShell/PowerShell/releases/tag/v7.7.0)
matched SHA-256 `7C74E03B20A75B59715847439D046A6214B1863EE79B187872980F139BB4A05F` before extraction into
the fixture. The Store and extracted builds both printed the marker under the normal user token.

| Launch from the confined agent | Result |
| --- | --- |
| Store alias (`pwsh.exe` on `PATH`) | `where` found no executable. `cmd` returned 9009. |
| Store package executable by absolute path | Access is denied, exit 5. |
| Extracted official x64 PowerShell 7.7.0 by relative path | `System.Security.SecurityException` during console startup, exit −532462766 (`0xE0434352`), twice. |
| Windows PowerShell 5.1 control | Requested registry access is not allowed, exit −65536. |

The portable run's .NET host trace recorded the app-local `pwsh.dll`, loaded `hostfxr.dll` and
`hostpolicy.dll`, and identified `coreclr.dll` in that same fixture directory. The managed stack reached
`RegistryKey.OpenSubKey` from `GetPolicySettingFromGPOImpl` while the console parsed its arguments.
The v7.7.0 [console parser](https://github.com/PowerShell/PowerShell/blob/v7.7.0/src/Microsoft.PowerShell.ConsoleHost/host/msh/CommandLineParameterParser.cs)
checks the user policy first. The tagged [policy implementation](https://github.com/PowerShell/PowerShell/blob/v7.7.0/src/System.Management.Automation/engine/Utils.cs)
maps that lookup to `HKCU\Software\Policies\Microsoft\PowerShellCore\ConsoleSessionConfiguration`.
The registry path is inferred from the stack and matching source. The run obtained no per-operation
registry trace or complete filesystem access list.

## Shell selection

Keep `cmd` for the confined Shell on this evidence. The installed Store build failed at launch, and the
portable build reached the engine but failed before running the probe command. Decision 3(c)'s condition
for switching the Shell and adding a new `agora doctor` message was not met.
