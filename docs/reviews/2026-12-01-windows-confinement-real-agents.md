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

## 2026-12-04 recheck after option (b) (t-799)

On WHITE, built `a70d9f098ae735f9306b9d56ae2d29ec0393c773` with `cargo build --locked -p agora`. This includes the published
t-965 token change (`6594b00a4` and `75841adb4`). The probes ran in disposable `C:` checkouts and nodes with `sandbox = worktree`
and `AGORA_WINDOWS_CONFINEMENT=1`. The executable copies and output files were in those checkouts. The live node and installed agent
configuration were left alone.

| Probe | Result on option (b) |
| --- | --- |
| CMD | Wrote its success marker. |
| Windows PowerShell 5.1, `-NoProfile` | Exited `-65536` during initialization with `Requested registry access is not allowed.` The success marker was absent. |
| Git Bash, `--noprofile --norc` | The MSYS runtime failed during startup with `NtCreateDirectoryObject` status `0xC0000022`. The shell command did not run. |
| Staged native Claude Code `2.1.336` and Codex CLI `0.172.0`, `--version` | Both exited `0`. Codex warned that its PATH aliases could not be created (`os error 183`). The test used the native executable, separate from the installed Bun launcher. |
| Node.js `26.13.0`, `spawnSync` | Piped stdio returned `EPERM`. Inherited stdio started the child and returned `0`. See ADR-0105. |
| Node.js TCP to a disposable IPv4 loopback listener | The confined process sent the expected payload, the listener received it, and the client exited `0`. |
| PowerShell 7.7 from the Store (`pwsh`), from `cmd` in a confined terminal | Does not start: "'pwsh' is not recognized" through its alias, "Access is denied" through the package's `pwsh.exe`. So the Store package's own job, which an unconfined terminal's `pwsh` escapes into, never holds a confined agent's process (probe `store_pwsh_job_probe`, white/agent-73). |

The earlier scratch `RESTRICTED` candidate (`2fa45d811`) allowed PowerShell 5.1 to start. That result applies to that candidate;
the published option (b) leaves the registry restriction in place. The version probes did not exercise the normal launcher,
interactive agent startup, provider requests, or tool execution through an authenticated agent. The existing Codex home
`label_failed` report was not retested because this recheck used disposable folders. External network reachability remains unmeasured.

## 2026-12-05 real kinds at current main, without the profile (t-799)

On WHITE, `cargo build --locked -p agora` of `d6e969f99` from a clean export. At the person's request nothing under the profile was
changed or granted, so every place the node or a tool takes from the environment pointed into one scratch folder on `D:`:
`AGORA_HOME`, `USERPROFILE`/`HOME`, `APPDATA`, `LOCALAPPDATA` (so the ACL ledger too), `TEMP`/`TMP`, `CODEX_HOME`,
`CLAUDE_CONFIG_DIR`, and a `PATH` of the scratch `bin`, the Windows folders and Git's `cmd`. That `bin` held copies of the two program
files only (Claude Code 2.1.337's `claude.exe` and Codex 0.174.0's native `codex.exe`); no settings or logins were copied, so neither
tool was signed in. The node ran outside the tool session's job (`Win32_Process.Create`), with `sandbox = worktree` and
`AGORA_WINDOWS_CONFINEMENT=1`, on a fresh `git init` project. Every ledger line was under the scratch folder, the Windows folders or
the scratch folder's parents on `D:` (none under `C:\Users`), and after the stops the ledger was empty and no entry of a confined SID
was left on `D:\`, its folders above the project, `C:\Windows` or `System32`. The live node's ledger folder stayed empty.

| Kind | Result |
| --- | --- |
| Any kind, project or tool home with `D:`'s default ACL | Refused before start, `label_failed`: the user owns the folder but has no `WRITE_OWNER` there (`Authenticated Users` Modify only), so its Low label cannot be set. This is ADR-0050 Amendment B, decision 2 (`SELF_GRANT_WRITE_OWNER = false`). Cut to the user, SYSTEM and Administrators, the same folder works. A fresh folder below the checkout also carried another tool's explicit sandbox entries (`CodexSandboxUsers` Modify). |
| Shell | Starts in 1–2 s at Low integrity. |
| Codex, its home not in `sandbox.write` | Starts, then ends at once and is restarted four times: it cannot open `CODEX_HOME\state_5.sqlite` (SQLite code 14), prints "Codex couldn't start because its local database appears to be damaged", and exits. This is the confined form of "a tool's home must be opened". |
| Codex, the scratch `CODEX_HOME` in `sandbox.write` | **Starts and draws its sign-in menu** (the 12-01 run ended in about a second). It writes its SQLite files, `config.toml` and `.sandbox`. The node reads that menu as **Idle**, which is wrong: it waits for the person (follow-up). |
| Claude Code, the scratch `CLAUDE_CONFIG_DIR` in `sandbox.write` | **Starts and draws its first-run theme picker** (the 12-01 run drew nothing in 60 s). It stays Unknown there, as it would unconfined on a first run. `claude -p` reaches "Not logged in · Please run /login". It wrote `changelogLastFetched`, so its own network worked. |

| Probe in the confined Shell | Result |
| --- | --- |
| `git status` | **Fails** with `fatal: cannot use \\?\D:\...\git-config\agent-<id>.ignore as an exclude file` (exit 128). Git for Windows 2.56.1 refuses the verbatim `\\?\` spelling of the node-written `core.excludesFile` (G015), confined or not. Fixed in the same change as this section: the node writes the plain spelling. |
| Windows PowerShell 5.1 | Unchanged: "Requested registry access is not allowed.", exit -65536. |
| Git Bash | Unchanged: `NtCreateDirectoryObject(\BaseNamedObjects\msys-2.0S5-…): 0xC0000022`. |
| `curl.exe` (schannel), HTTPS | **Fails**: `schannel: AcquireCredentialsHandle failed: SEC_E_NO_CREDENTIALS (0x8009030e)`. The same command unconfined returns 200. |
| `curl.exe`, plain HTTP | 200. So the network is reachable; Windows' own TLS (schannel) is not usable from the confined token. Tools with their own TLS (Bun's, Rust's) are not affected; anything on schannel is (curl, git's schannel backend, PowerShell, .NET). |
| `claude --version`, `codex --version` by bare name | Both work; their scratch folder is opened as a bare program's folder. Codex warns it cannot create its PATH aliases. |

Each kind, its smallest cause and who decides:

- **`label_failed` on a data volume** (any project on `D:` with the default ACL): needs a decision, not a Windows-only fix: turning
  `SELF_GRANT_WRITE_OWNER` on needs an amendment to ADR-0050 Amendment B.
- **A tool's home**: the owner lists it in `sandbox.write`; with that, Codex and Claude Code start confined. Opening the real `~\.codex`
  and `~\.claude` (which hold the logins) was left out at the person's request, so `label_failed` on the real profile folders and a
  signed-in session stay unmeasured.
- **Codex's sign-in menu read as Idle**: a screen rule (manifest), not Windows-specific.
- **git**: Windows-only, fixed (the node's git config names its files without `\\?\`). Left (agent-73): `plain_spelling` keeps `\\?\`
  where the plain spelling would name another file (a path over `MAX_PATH`, a trailing dot or space, a device name), so a node data
  folder like that would still give confined git the same refusal. Rare; noted here only.
- **schannel TLS**: Windows-only. Narrowed down and, for git, worked around in t-2847 (next section).
- **PowerShell 5.1 and msys**: unchanged, as in 12-04.

Not measured: a signed-in agent, a prompt, a tool call, the real tool homes, and Node-based tools (Node was not on the scratch `PATH`;
ADR-0105 is unchanged).

## 2026-12-06 schannel under the confined token (t-2847)

Measured on WHITE by white/agent-85. Tokens were made one property at a time (`CreateRestrictedToken`, `CreateProcessAsUser`, a
throwaway C# probe) and each ran `curl.exe -I https://example.com` (`System32`, schannel):

| Token | Result |
| --- | --- |
| A plain copy of the user's token | 200 |
| Low integrity only | 200 |
| Every privilege dropped only | 200 |
| The production token (agent SID, `Everyone`, `Users`; Low; no privileges) | `SEC_E_NO_CREDENTIALS` |
| The same at Medium, with privileges kept, or with the logon SID added | `SEC_E_NO_CREDENTIALS` |
| A wide restricting list (user, logon SID, `Everyone`, `Users`, `Authenticated Users`, `Interactive`, …) | `SEC_E_NO_CREDENTIALS` |
| `WRITE_RESTRICTED` with the production list | `SEC_E_NO_CREDENTIALS` |

Any restricting SID is enough, whatever it grants. `QuerySecurityPackageInfo` shows why: Schannel's capabilities are `0x004107b3`,
without `SECPKG_FLAG_RESTRICTED_TOKENS` (`0x80000`); NTLM, Kerberos and Negotiate have the flag. The security system refuses a
restricted caller of a package without it, so no ACL or key-store grant helps (ADR-0050, note of 2026-12-06).

Under the production token:

- `git ls-remote https://github.com/git/git` with `GIT_CONFIG_NOSYSTEM=1` fails the same way: Git for Windows 2.56.1 uses schannel by
  default, also without its system file.
- With `http.sslBackend = openssl` it works. Git for Windows ships OpenSSL (`libcurl-openssl-4.dll`) and its CA bundle.
- Git's own `curl.exe` stays on schannel; `CURL_SSL_BACKEND=openssl` does not change it.
- A git without the backend named (`bogus`) still runs `status`; only HTTPS stops.

The fix: the node-written git file holds `[http] sslBackend = openssl` on Windows (ADR-0078, note of 2026-12-06). Checked end to end
with a scratch node built from the change (the t-799 setup: scratch home, project and tool folders, no profile path). A confined Shell
ran:

- `git ls-remote https://github.com/git/git HEAD`: the commit id.
- `git status`: works.
- `curl.exe -I https://example.com`: still `SEC_E_NO_CREDENTIALS`, as expected.

The generated file read `[core]` with the two copies, then `[http] sslBackend = openssl`.

Left, Windows only: other schannel programs (`System32` `curl`; by the same rule, not run here: PowerShell 7 and other .NET programs, and cargo where it uses schannel) cannot use HTTPS
confined. Making them work needs a token without restricting SIDs, a change to ADR-0050's decision 1 that is not made here. Confined git
trusts Git's CA bundle, not the Windows certificate store (`docs/security/threat-model.md`, T8).

## 2026-12-06 `agora confinement prepare-folder` on `D:` (t-2858)

Run by white/agent-73 with a debug build of `main` plus the change. The node was a scratch one: its home on `C:` under `%TEMP%`,
`sandbox = worktree`, and the Windows switch on for that run only. The project was a scratch folder on `D:`, created there, so it had
the drive's default ACL (`Authenticated Users` Modify) and the explicit sandbox entries another tool adds on this machine. A Shell agent
was started each time.

| Step | Result |
| --- | --- |
| A confined start before | Refused, `label_failed`, with the new words naming the command. `agora doctor` run in the folder listed `confined-folder-unlabelable` with the folder. |
| `agora confinement prepare-folder <folder>` | It printed the old and the new DACL and where the old one was kept; the new one was `D:PAI` with the user, SYSTEM and Administrators. A second run said the folder already fits and changed nothing. |
| A confined start after | It started. It wrote a file in the folder, and the folder carried the agent's own entry and the Low label while the agent ran. |
| The agent stopped | The label and the agent's entry were gone. |
| `--undo` | The folder got its own entries back exactly; the record was removed. A second `--undo` found no record. A confined start was refused again with `label_failed`. |

What `--undo` gives back here is the same access in another layout. This folder's DACL had been rewritten by the other tool: its
parent's entries were copied as its own, and inheritance was still on. With inheritance turned back on, its parent's inherited entries
come back beside its own, so `icacls` lists those twice. A folder that took its parent's entries the usual way comes back exactly
(`a_fitted_folder_takes_the_label_and_its_old_permissions_come_back_exactly`).
