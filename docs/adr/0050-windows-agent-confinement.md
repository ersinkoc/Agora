# 0050. Windows agent confinement: a restricted token with a per-agent SID
Status: Accepted
Date: 2026-11-11

Built, and switched off (`ENABLED = false`). Measured with real agents on 2026-12-01 ([review](../reviews/2026-12-01-windows-confinement-real-agents.md)):
it does not hold yet. The Shell kind and git work confined, and the switch changes nothing under the default policy. Claude Code,
Codex and WrongStack do not start or end at once: their homes and folders under the profile are closed, Node and Bun cannot start a
child on pipes, msys and Windows PowerShell 5.1 do not start, and structured kinds are refused. It stays off until the four
conditions in that review hold.

Maintainer review (2026-11-11): changes requested. The decision supplied in the working session was
"0050 değişiklik, 0051 kabul". The revised design below was then accepted ("0050 kabul").

## Required revision

The proposed Low token protects higher-integrity objects from writes. It does **not** select a set of writable paths:
any other Low-labelled object allowed by the user's DACL can still be writable, including another agent's Low-labelled
workspace. Reads, including node credentials, remain open. The claims below that writes are confined to the worktree are
therefore not an enforceable replacement for ADR-0047's `worktree` policy.

Before acceptance, revise the design to either enforce the existing path and read restrictions, or propose a separately
named, explicitly weaker policy with its own consent and threat-model treatment. The existing `worktree` and
`worktree-offline` settings must keep refusing startup on Windows until their stated restrictions can be enforced.
Specify how per-agent Git metadata is separated from the checkout's common Git directory: lowering the common directory's
integrity would expose other worktrees. Include the ownership, inheritance and restoration of labels, failure cleanup,
and inherited writable handles in that design.

Acceptance evidence must include real Windows tests for writes inside and outside the allowed paths, a second agent's
Low-labelled workspace, protected node files, child processes and reparse points. Merely refusing a Medium-labelled file
does not prove path confinement. This follows the distinction between integrity checks and DACL checks in
[Microsoft's MIC documentation](https://learn.microsoft.com/en-us/windows/win32/secauthz/mandatory-integrity-control).

Maintainer decision (2026-11-11): the revised proposal below is accepted ("0050 kabul"). The original proposal further down is superseded.

## Amendment B (accepted by the maintainer 2026-11-11: "0050 Ek B kabul"): Low integrity, the ancestor entries, and a refusal before start

**Why an amendment.** The revised decision below lists `Everyone` and `Users` among the restricting SIDs. A Windows machine showed (issue #230, messages in `comms`, 2026-11-11) that a folder whose ACL grants those
groups then satisfies both access checks with no entry for the agent, so writes and reads outside the allowed folders succeed there (`C:\ProgramData`, a data volume). The maintainer accepted "Amendment A" ("0050 Ek A kabul"): leave
`Everyone` and `Users` out and use the `ALL (RESTRICTED) APPLICATION PACKAGES` groups for the system folders. **Amendment A cannot be built**: `CreateRestrictedToken` rejects those SIDs (error 87), and with only the agent's SID
and the logon SID no system image loads. It was never merged (draft PR #237). Two designs were then measured on Windows 11 (draft PRs #252, #253).

**AppContainer** gives the strongest file and network rule and closes #230 for reads and writes, but in a real run it made `git` exit `0xC0000008` whenever it writes to the pseudo-console (the strict handle check policy
Windows turns on for AppContainer; it cannot be passed on to descendants); made msys programs (`sh`, `bash`, which Claude Code uses for its shell tool on Windows) fail at start (`0xC0000142`); hid `node` and `python` installed with
protected ACLs; and needs an administrator to grant `ALL APPLICATION PACKAGES` read on `C:\Users` and the drive roots before `git commit` can `stat` its way to the root. **Not adopted** for now; it stays the candidate for a later network rule.

**Low integrity alone** does not separate agents: every folder an agent may write is labelled Low, and where it also grants `Users` write (ProgramData, a parent with a broad grant) every confined agent can write there
(measured: a second agent's folder was written).

**Decision (replaces decision 1's SID list and Amendment A):**
1. Keep the restricted token of decision 1: restricting SIDs are the agent's SID, `Everyone`, `Users` and the logon SID, all privileges dropped, inside the job object. (Amendment C as built, t-817 (b): the agent's SID, `Everyone` and `Users` only.)
2. **Run it at Low integrity** and put a Low mandatory label on exactly the folders the agent may write. Writes to anything at Medium integrity (the whole user profile, the data volumes, every `Users`-writable folder such as
   ProgramData) are refused whatever its ACL grants. This closes the write half of #230. Where the user cannot set the label (a folder that grants Modify only through `Authenticated Users`), the folder is refused as in 4.
3. **Ancestor entries** (the prototype in #253): for each allowed folder, a non-inheritable `FILE_READ_ATTRIBUTES | FILE_TRAVERSE | SYNCHRONIZE` entry for the agent's SID on each folder above it that the user may change,
   written without walking the folder's children, recorded in the ledger first and undone with the rest. Folders the user may not change are skipped (the `Users` entry of the restricting list covers `C:\Users` and the drive roots).
4. **Refuse before start.** The node answers `agent.sandbox_unavailable` (the reason in a field) when an allowed folder, or a folder the agent would be given, grants `Users` or `Everyone` write access (since 2026-12-01 also the logon SID of the node's process, which is in every confined agent's restricting list: ADR-0083 Amendment A's review) or cannot be labelled. A
   Low-labelled folder that also grants `Users` write is what lets a second agent in; it is detectable, so it is refused instead of promised away. `agora doctor` reports the same.
5. **Reads are weaker than on Linux and macOS, and the documentation says so**: files that grant `Users` or `Everyone` read (many data folders, `Program Files`) stay readable to the agent; files only the user may read (`%USERPROFILE%`,
   the node's keys, other agents' folders unless they inherit a broad read grant) are refused. The `worktree` policy on Windows therefore means **writes only below the allowed folders; user-private reads refused**. A read allow-list is not claimed.
6. Still no network rule (`worktree-offline` stays refused on Windows, as on Linux; macOS has it, ADR-0047 implementation note); AppContainer is the path to one.

**Acceptance evidence** (real Windows, in CI and on a real machine; `ENABLED` stays false until both pass): writes outside refused in three parents (`%TEMP%`, a data volume, `C:\ProgramData`), including by a child process; a second
agent's folder refused for writes, and an allowed folder that grants `Users` write refused before start; user-private files unreadable; `cmd`, `git` (with commit, under the profile and on a data volume), `node`, `python`, `sh` start; ConPTY
output, input and resize work at Low integrity; the Low label and every ledger entry are gone after a normal stop, a killed agent and a node crash; the grant time of a large `sandbox.read` folder is reported.

## Amendment C (2026-12-03, t-817): `RESTRICTED` in place of the logon SID in the restricting list

Status: Accepted (the maintainer, 2026-12-03: "K1-K23 arsındaki her şeyi tek tek onaylıyorum", decision K10). **Built in 06a622153 and reverted the same day**
(the first correction below); **built as (b), `RESTRICTED` not used** (the second correction, accepted by the maintainer on 2026-12-04;
it replaces "What changes" below).

Correction (2026-12-03, t-817): built in 06a622153, reverted: RESTRICTED opens every HKCU key that grants RESTRICTED read
(measured: a confined `reg query` of `HKCU\Software` and of a `HKCU\Control Panel` value succeeded with it and was refused with the
logon SID; `HKCU`, `Software`, `Environment` and `Control Panel` grant `NT AUTHORITY\RESTRICTED` ReadKey); the fix is pending, and T100
stays open until then.

Correction (2026-12-03, t-817; Accepted (the maintainer, 2026-12-04: "ikisini de onaylıyorum, devam et")): **built as (b), `RESTRICTED` not used.** The restricting SIDs are
the agent's SID, `Everyone` and `Users`: neither the logon SID nor `RESTRICTED`. The window station and desktop the agent starts on
grant the logon SID (and `RESTRICTED`) what a program that loads user32 needs, so the agent's own SID is given the least of it for as
long as it runs: `0x20060` on the station (`READ_CONTROL`, `WINSTA_ACCESSGLOBALATOMS`, `WINSTA_EXITWINDOWS`) and `0x83` on the desktop
(`DESKTOP_READOBJECTS`, `DESKTOP_WRITEOBJECTS`, `DESKTOP_CREATEWINDOW`), measured bit by bit (dropping any of the first five fails the
start of `node` and `git`; `DESKTOP_CREATEWINDOW` lets a message-only window be made). Not the clipboard, the screen, hooks, switching,
nor the right to change either object's permissions. `WINSTA_EXITWINDOWS` likely lets the agent log the user off (no privilege is
needed for that), which ends the session's node, holder and shell: a residual of T100, as it was with the logon SID, and not tried.
A grant that cannot be made refuses the start (`agent.sandbox_unavailable`, reason `window_station_refused`). The entries are written to the confinement ledger before they are added (one
`#window` line with the session, station, desktop and SID, after every other line), taken back when the agent ends unless a relaunch
still uses them, and after a crash at the node's next start (a line of another session, or an entry already gone, counts as done).
Amendment B, 4 is unchanged: a write grant to the logon SID is still refused before start, though no confined token holds it now.
Measured on WHITE (`docs/reviews/2026-12-03-windows-confinement-b.md`), per candidate: start of `cmd` / start of Windows PowerShell 5.1
/ ending explorer (T100) / reading three `HKCU` keys / making a `Local\` name:

| Candidate | cmd | PowerShell 5.1 | T100 | HKCU | `Local\` |
|---|---|---|---|---|---|
| The logon SID (before) | starts | fails | **ended** | refused | **made** |
| `RESTRICTED` (06a622153, reverted) | starts | starts | refused | **read** | refused |
| (b), as built | starts | fails (as before) | refused | refused | refused |
| (b2), a private window station per agent | not buildable: `CreateWindowStationW` refuses a normal process (5) | | | | |

Under (b) `node`, `git` and `python` start; Git's `sh`/`bash` fails as under both others (msys, ADR-0105). Windows PowerShell 5.1 fails
as it did before (it reads `HKCU`); a confined Shell uses `cmd`, and `agora doctor` says why (a limit, not a to-do: the note of
2026-12-14 below). Tests:
`winconfine` (the restricting list, T100 against a normally started DACL, the window entries going with the agent and after a crash,
a line of another session left alone, a ledger kept when an object cannot be opened, the stop event) and `winsandbox` (T100, `HKCU`
with a machine key as control, `Local\` names and a user32 program starting). Each is red without the change, except `HKCU`, which
the logon SID already kept closed: it is red under `RESTRICTED`.

**What changes.** Decision 1 and Amendment B, 1: the restricting SIDs become the agent's SID, `Everyone`, `Users` and `RESTRICTED`
(`S-1-5-12`), no longer the logon SID. Amendment B, 4: the refusal before start refuses a write grant to `RESTRICTED` where it refused
one to the logon SID. Nothing else changes: the Low integrity level, the per-agent entries, the labels and the ledger stay as they are.

**Why.** T100 (`docs/security/threat-model.md`), measured 2026-12-03 on WHITE with User Account Control on: a confined agent can end
the user's normally started processes (the node, the holder, the person's shell, explorer). Their default DACL grants the logon SID
`0x121411`, `PROCESS_TERMINATE` included; the restricting list holds the logon SID; and the Medium label (no-write-up, no-read-up) does
not refuse `PROCESS_TERMINATE`. The logon SID was in the list because the window station and the desktop refuse a process without it.
They grant `RESTRICTED`, the SID Windows provides for restricted tokens, the same access (`WinSta0` `0xf037f`, the `Default` desktop
every desktop right), so the agent starts with no session object changed and no grant added.

**Measured on WHITE, 2026-12-03, today's token, then this amendment's:**
- A confined process (ConPTY, the node's own `spawn`) opens the live node, the holder and explorer for `PROCESS_TERMINATE` (opened and
  closed, nothing ended): granted for all three today; refused for all three under this amendment.
- `cmd`, `git` and `npm` start and work under both. PowerShell fails today ("Requested registry access is not allowed") and starts
  under this amendment. Node's `child_process.execSync` fails with `EPERM` under both (not changed here).
- The `agora-platform` tests pass under both, except the stop-event test: under this amendment the agent cannot create named objects in
  the session's `Local\` namespace, so it can no longer take the name of another process's stop event. That is stricter; the test
  states it.
- Not measured separately, but it follows from the check: a pipe or other object that grants only the logon SID is no longer reachable
  to an agent (stricter).

**Caveats.** A process whose DACL grants `Everyone` or `Users` `PROCESS_TERMINATE` stays endable (rare; the same for any restricting
list that holds those two). Real agents (Claude Code, Codex, a shell, PowerShell) under this amendment are not measured yet: t-799,
white/agent-74. The T100 test gives its targets the normal desktop DACL itself: a process started from a Claude Code tool shell or
through WMI gets a DACL without the logon SID, so the test passed falsely there before this was known.

**Note, 2026-12-06 (t-2847, white/agent-85): Windows' own TLS does not work under this token.** A confined process that uses schannel fails
HTTPS with `SEC_E_NO_CREDENTIALS`; plain HTTP works. Measured: `curl.exe` in `System32` and Git for Windows by default; PowerShell 7 and
other .NET programs fail by the same rule but were not run (PowerShell 5.1 does not start confined at all).
Measured on WHITE with tokens made one property at a time: a plain copy, Low integrity alone and all privileges dropped alone pass;
every token with restricting SIDs fails, at Low or Medium, with the logon SID added, with a wide list (the user, the logon SID,
`Everyone`, `Users`, `Authenticated Users`, `Interactive`) and as `WRITE_RESTRICTED`. The cause is not an ACL: the Schannel package's
capabilities (`QuerySecurityPackageInfo`, `0x004107b3`) lack `SECPKG_FLAG_RESTRICTED_TOKENS` (`0x80000`), which NTLM, Kerberos and
Negotiate have, and the security system refuses a restricted caller of such a package. No folder or key grant changes it; only a token
without restricting SIDs would, which this ADR's decision 1 rules out. What is done instead: a confined agent's git is set to OpenSSL
(ADR-0078's 2026-12-06 note). Tools with their own TLS (Bun's, Node's, Python's, rustls) are not affected. Other schannel tools cannot
use HTTPS confined; changing that is a decision on the token, not made here.

**Note, 2026-12-14 (t-6742, white/agent-134): neither PowerShell starts in a confined agent, and that stays.** Measured on WHITE
([the review](../reviews/2026-12-11-pwsh7-confined.md#measurement-2026-12-14-t-6742-the-cause-is-the-closed-hkcu-hive-so-this-is-a-limit)):
Windows PowerShell 5.1 and PowerShell 7.7.0 start without confinement and fail with "Requested registry access is not allowed" with it.
The confined token opens no key of the user's hive, `HKCU` itself included, and PowerShell reads a policy value there on every start,
whether or not the key exists. Granting it would take read and traverse for `Users` or `Everyone` on `HKCU`, `Software`,
`Software\Policies` and `Software\Policies\Microsoft`, written into the user's registry for each start: a hive this ADR keeps closed
on purpose (Amendment C), opened to every confined agent. So the Windows `worktree` profile has no PowerShell; the confined Shell is
`cmd`. Nothing in the token changes.

**Note, 2026-12-06 (t-2858, white/agent-73): `agora confinement prepare-folder`.** Amendment B's decision 2 stays: Agora never changes
a folder's ACL by itself (`SELF_GRANT_WRITE_OWNER = false`). The maintainer, 2026-12-05 ("evet aynen öyle kanka", recorded in
`docs/backlog/decisions.md`): the `label_failed` refusal and `agora doctor` name the fix, and an explicit command fits one folder when
the person runs it.
- `agora confinement prepare-folder <path>` (`crates/agora-platform/src/prepfolder.rs`, Windows code in `winconfine.rs`) gives the
  folder a protected DACL: full control for the user, SYSTEM and Administrators, inherited below. That is the layout t-799 measured to
  work. The system propagates it to everything that inherits.
  - It refuses a drive's root, the user's profile or a folder holding it, another user's profile (anything in the profiles folder
    outside one's own, `Public` too), the Windows folder, Program Files (both) and ProgramData or a folder in them, a link or junction,
    and anything not a folder. The profile is the one the process's token names (`GetUserProfileDirectoryW`), never `%USERPROFILE%`.
  - A folder the confined start's own walk (`broad_writer_below`) already accepts is left unchanged. After the change the same walk runs
    again, and a folder below with entries of its own that is still refused is named, not passed over.
  - Before anything changes, the folder's DACL (SDDL) is written to `<node home>/confinement/prepared-folders`. Confined agents are not
    given that folder.
- `--undo` sets the recorded DACL back.
  - It refuses a folder whose DACL changed since the fit (`changed_since`).
  - A folder that took its parent's entries the usual way comes back exactly.
  - A folder another tool had rewritten (on WHITE's `D:`, its parent's entries copied as its own, inheritance on) gets back its own
    entries and its protection. Turning inheritance back on adds its parent's entries again: the same access in another layout.
    `SetFileSecurityW` could not write the old layout back, since it drops the auto-inherited flag or marks the DACL protected
    (measured).
- **Measured on WHITE** with a scratch node (`sandbox = worktree`, the switch for that run only) and a scratch project on `D:`:
  1. A confined Shell was refused with `label_failed`, and `agora doctor` in the folder said `confined-folder-unlabelable`.
  2. After the command, a confined Shell started there, wrote a file, and the folder carried the agent's entry and the Low label.
  3. After the agent stopped, the label was gone.
  4. `--undo` gave back the folder's own entries, and the refusal returned.
- No new protocol message or parameter: the refusal's words changed, and `confined-folder-unlabelable` is a new doctor check.

**Note, 2026-12-06 (t-3040, white/agent-85; agent-191 decides under the maintainer's decide-by-recommendation rule): Amendment B, 4 no
longer refuses a write grant to the logon SID.** Amendment B, 4 refused a folder or socket the node's logon SID may write because
every confined token held that SID in its restricting list. Since t-817 (b) none does (`winconfine::restricted_token`: the agent's
SID, `Everyone` and `Users`). The refusal (`winconfine::refused_writers`)
now names `Users` and `Everyone` only, the groups every confined token still holds there.
- **Measured on WHITE**, with a scratch node built from this change and a confined Shell in a scratch project whose DACL also lets the
  node's logon SID write:
  - The start is no longer refused.
  - The Shell's token, read from outside: restricting SIDs are the agent's SID, `Everyone` and `Users`; the logon SID is only among its
    ordinary groups.
  - The same Shell, asked to write into a folder labelled Low whose DACL lets only the user, SYSTEM and that logon SID write, was
    refused. It wrote in its own folder.
- **Tests** (`winconfine`): `a_folder_only_the_logon_sid_may_write_is_closed_to_a_confined_token` (the production token at Low;
  refused, and allowed once its own SID has an entry, so the refusal is the restricting check's) and
  `a_write_entry_for_the_logon_sid_is_no_broad_write_grant` (folder and socket; red with the old refusal).
- Nothing else changes. The self-grant path (`SELF_GRANT_WRITE_OWNER`, off) still uses the logon SID for its own grant.

## Amendment D (Accepted, 2026-12-16, t-8590) — Read access to one confined run's hook settings

Status: Accepted 2026-12-16, the maintainer, 2026-12-16 (quote on [decisions.md](../backlog/decisions.md)); the earlier status was Proposed.

ADR-0118 gives an agent a node-generated settings file when its confinement can open that exact file.
On Windows, propose an explicit exception for this file beneath the node's protected directory.
The existing settings argument and hook report protocol carry it.

1. **One object per launch.** The node creates a fresh owner-private settings file under its protected
   hooks directory. It supplies the grant directly to the platform. The grant targets a plain,
   node-owned file with a single name, opened from a trusted directory handle without following
   reparse points along the relative path. The file receives a non-inheritable entry for the run's
   restricting SID with only the read and metadata rights the tool needs. Give ancestors only the
   non-inheritable traversal and metadata rights required to open the named file. Preserve the integrity
   label. Directory listing, writes, delete and access-control changes stay outside the grant.
   [Restricted tokens](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-createrestrictedtoken) ·
   [File security and access rights](https://learn.microsoft.com/en-us/windows/win32/fileio/file-security-and-access-rights)
2. **Grant and revoke by handle.** Record the run SID and the volume and file identity in the per-spawn
   ledger before changing the ACL. Keep the file and necessary directories open without delete sharing
   while the tool can reopen the settings by name. Handles held by the node are non-inheritable.
   A replacement file must never receive the grant or have its ACL changed by recovery. Recovery
   reopens without following reparse points and verifies identity before removing an entry. When
   recovery cannot verify identity, it retains the record for diagnosis and leaves the object alone.
   [SetSecurityInfo](https://learn.microsoft.com/en-us/windows/win32/api/aclapi/nf-aclapi-setsecurityinfo) ·
   [CreateFile sharing rules](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew)
3. **End the previous grant before SID reuse.** The same agent may reuse its SID to reach its mesh
   endpoint. A newly named file alone does not isolate a reused SID from a surviving job. Confirm
   the previous job ended and its grant was removed before giving that SID another settings file.
   Take back partially applied entries after a failed launch and use the ledger after a crash.
   Removing an ACE governs future opens. Job teardown closes handles already held by the agent.
   If the prerequisite checks or the grant fail, the launch uses screen detection without the
   settings argument.

### Acceptance evidence

- On WHITE and in Windows CI, prove with the production restricted token that the tool reads its
  generated settings and sends a normal hook report. Compare access before the grant, while the
  run holds it and after cleanup. Verify the tool and a child process cannot read sibling files,
  other runs' settings or node credentials, list the directory, write the file, rename it, delete
  it or modify its ACL.
- Check replacement and rename during grant and recovery, rejection of links and reparse components,
  handle non-inheritance and failed-launch rollback. Verify another object at the recorded name
  keeps its own ACL.
- Check normal stop, a killed job, failed launch and node crash and restart. Include overlapping runs
  with distinct SIDs and a relaunch that would reuse a SID while the prior job survives. Verify the
  supported Claude build loads the file under the current Windows confinement policy before adding
  the shipped capability.

### Build note (t-10581)

- **S1, the platform step.** `Sandbox::hook_settings` names the node's hooks folder, the file below it and the grant journal. A
  confined ConPTY start grants the file between the job and the first resume, through t-9491's `HookSettingsGrant`. A grant that
  cannot be made ends the never-run process and its job, and fails the start with `hook_grant_refused`, so the caller can start it
  without the file. The folders above the hooks folder get the ledger's traverse-only entries, as every ancestor of a grant does. The
  run's terminal ends the job when it is dropped; the wait for its processes and the take-back run on a thread of their own, and
  anything not proven or undone keeps its record (the SID is quarantined). A confined Windows run is always the node's own terminal:
  the holder starts none.
- **S2, the startup sweep.** A journal record (version 2) names the process that holds the grant's job, by pid and creation time.
  The job is unnamed, kill-on-close, cannot be broken away from and its handle is not inherited, so once that process is gone the job
  and everything in it have ended. `sweep_hook_grants`, called once at the node's start before any confined launch, marks such a
  record ended first, then takes back exactly the recorded entries from the objects that are still the recorded ones, and removes the
  record. A node that exits while its take-back still waits is the case it is for. It keeps, unchanged: a record whose holder still
  runs (this node's own live grant, or an older node still ending), a version 1 record still pending, an unreadable record, and one
  whose objects were replaced or are gone. A kept record keeps its SID from a new grant. A record kept for a holder that never ends
  (a hung old node) stays until that process ends; the node step names a kept record and its holder in `agora doctor`.
- **S3, the node.** At each start, before any agent, the node sweeps the journal (`<data>/hook-grants`) for its hooks folder
  (`<data>/hooks`). A confined agent's hooks file (`hooks_for`, `HOOK_SETTINGS_BY_HANDLE`) is `<agent>.<16 hex>.json`, a fresh name at
  each start, given through `Sandbox::hook_settings` and never through `read`; the earlier one is removed. A start whose grant is
  refused (`hook_grant_refused`, a pending record of the same SID included) starts once more without the file's arguments, the grant
  and its report socket and token, with the same SID and profile otherwise, and logs the reason. A restart after a crash keeps the
  start's file and SID: while the earlier run's grant is still being taken back it starts on its screen. `agora doctor` names each
  record the journal keeps (`hook-grant-kept`, with the reason code and the holder's pid). Each start makes a new agent SID, so a kept
  record holds back no later start. No changelog entry: Windows confinement is still off in every build (`AGORA_WINDOWS_CONFINEMENT`).
- **S4, WHITE.** Through a real node with `AGORA_WINDOWS_CONFINEMENT=1`, a confined `agora-fake-agent` with a Git Bash hooks kind
  reads its granted file and runs the hook of each event it names; without the grant it reads nothing and runs none
  (`self_report.rs` `a_confined_windows_agents_hooks_file_is_granted_by_handle_and_read`). Its hook commands fail in msys at start
  (`0xC0000142`, as above), so no state is reported: the grant waits for a hook shell that starts confined (Git Bash, or PowerShell 7
  once its HKCU policy read is given).
- **The limit of that proof.** A process of this user that is not confined, at the node's level, could copy the node's job handle
  while the node runs and keep the job alive after the node is gone; the sweep would then take the job for ended. Taking the entries
  back only removes read access, so the cleanup side is safe. No later grant goes to that SID: each start of an agent makes a new
  agent SID (`new_agent_identity`), kept only by the restarts after a crash within that start, and the sweep runs only when a node
  starts, after which every agent is started anew. So a process of the old run that lives on reaches no later grant. A confined agent
  cannot copy the handle anyway (its token is restricted and Low integrity, so it cannot open the node's process); only a process that
  already has all the user's rights can, as T79 says.
- **Opened by name.** The run reads the file by opening its full path. A tool that first looks the name up in its folder (`type`,
  `copy`, `findstr` use `FindFirstFile`) is refused, because the folder's listing is never granted.
- **A fresh name per launch (for the node step).** While a grant holds the file, without delete sharing, nothing can be renamed over it;
  a launch of the same agent whose earlier grant is still held writes its settings under a new name.

## Amendment E (Accepted, 2026-12-18, t-10808) — A hook shell that starts under confinement

Status: Accepted with option (b), the maintainer, 2026-12-18 ("adr ler için önerilerini onaylıyorum", relayed by agent-224,
about 23:35); the earlier status was Proposed. Built only as the recommendation below says: after the measurement passes. Not
built: the measurement failed (2026-12-19, below). The measurement is `crates/agora-platform/tests/hkcu_probe.rs` (ignored: it changes the running user's registry), run
only by the hand-started `.github/workflows/hkcu-probe.yml` on a disposable runner. It answers (1) with the Administrators group made
deny-only, as a standard user, and (2) and (4) with the production token; (3) is read from PowerShell's output.

**Measured, 2026-12-19 (CI run 50399821969, Windows build 26100, PowerShell 7 at the standard path): (1) fails, so neither option is
built.** A standard user may change the permissions of `HKCU` and `HKCU\Software`, but not of `HKCU\Software\Policies` and
`...\Microsoft` (error 5): those keys are protected and only SYSTEM and Administrators may write them, by Windows' design, so that a
user cannot change the policies set for them. With the entries added anyway (the runner's user is an administrator), PowerShell 7
got past its policy lookup and failed at a later registry read in its start ("A failure occurred during initialization: Requested
registry access is not allowed"), so the list in (3) is longer than these four keys. The control and another run's SID failed as
expected, and the keys' permissions came back unchanged. **Result: a confined Windows agent's hooks stay on its screen; a limit, not
a to-do.** Only a hook shell that reads none of the user's hive, or a token that may, would change it.

**Why.** Amendment D is built (t-10581): a confined run reads its hooks file. The hooks still cannot report. Claude Code runs a command
hook in Git Bash, or with `"shell": "powershell"` in PowerShell, and neither starts under this token (S4,
`self_report.rs` `a_confined_windows_agents_hooks_file_is_granted_by_handle_and_read`: every hook exits `0xC0000142`). Until one does, a
confined Windows Claude Code agent is read from its screen. Two openings are possible. Each widens the token for one thing, so this
amendment compares them and recommends one.

**(a) msys: its object directory.** The msys runtime (Git Bash's `sh`, `bash`) starts by creating, or opening, one object directory,
`\Sessions\<n>\BaseNamedObjects\msys-2.0S5-<key>`. Measured on WHITE (2026-12-01 review, Amendment C's table): `NtCreateDirectoryObject`
answers `0xC0000022`, and the runtime fails its DLL start. The session's object directory grants the logon SID and `RESTRICTED`, neither of
which a confined token holds (Amendment C).
- What it would take: the node creates that directory before the start, with an entry for the run's SID (and a Low label so a Low
  process may create objects in it), holds it while the run lives, and records it in the ledger like the window station entries.
- What it grants: `<key>` comes from the msys installation, so every Git Bash of the user on that installation uses the same directory.
  The runtime keeps the state its processes share there (its process table and shared memory). A confined agent would read and write the
  state the person's own unconfined Git Bash windows read, at Low integrity. That crosses this ADR's boundary in the direction it exists
  to close: the agent writes what an unconfined process trusts. The node cannot make the directory first when the person's Git Bash is
  already running; it would have to add the agent's entry to the person's live object.
- Only a separate installation avoids sharing the directory: a node-owned copy of Git's `usr\bin` runtime (its own `<key>`), given to
  the agent as Claude Code's Git Bash. That is a copy of hundreds of megabytes kept in step with Git for Windows. It still needs
  the session directory to allow the agent to create its own child directory, which the person's other programs also use.
- Size: a grant path for kernel objects (not in the platform today), crash recovery for it, and either the shared-state risk or the
  runtime copy.

**(b) PowerShell 7: the user's policy key.** PowerShell reads `HKCU\Software\Policies\Microsoft\PowerShellCore` on every start, and the
confined token opens no key of the user's hive, `HKCU` itself included (Note 2026-12-14). The note decided against a grant for `Users` or
`Everyone`, which would open those keys to every confined agent. Proposed instead: entries for the run's own SID only, the way the
window station and desktop entries work.
- What it would take: on each key between `HKCU` and the policy key, a non-inheritable entry for the run's SID with the least access the
  open needs (read on the key, never write, `WRITE_DAC` or delete). Written into the ledger before it is added, taken back when the run
  ends unless a relaunch still uses it, and after a crash at the next start (as `#window` lines are). Refuse nothing over it: if the
  entry cannot be made, that run keeps to its screen, as a refused hook file grant does.
- What it grants: that one run may open those keys and read their own values: the root values of the person's hive and the names of
  the keys directly below `HKCU` and `Software`, never a key below them, never another agent. The person's registry is written to for
  each start, as their window station and desktop are today.
- What is not known: whether the person may add an entry to `HKCU\Software\Policies` and `...\Microsoft` (that part of the hive is
  meant for administrators; if the person may not, (b) cannot be built without an administrator, and stops here), which further `HKCU`
  keys PowerShell 7 opens after the policy lookup (the 2026-12-14 run could not trace them without elevation), and whether Claude Code's
  PowerShell form starts `pwsh` and not Windows PowerShell 5.1 (which reads more of `HKCU`). PowerShell 7 is not installed by default:
  this helps only where the person installed it.
- Size: a registry grant path in `winconfine.rs` beside the window station entries (ledger lines, recovery, tests), the node giving a
  confined run the PowerShell hooks form (`native_claude_hooks` is for unconfined runs today), and the measurements above.

**Recommendation: (b), measured before it is built; (a) not.** (a) gives a confined agent write access to state the person's unconfined
shells read, or needs a private copy of the msys runtime; neither fits this ADR. (b) is a per-run grant to one SID on a few keys the
person owns, of the kind this ADR already makes, and its exposure is names and root values, not data. Build (b) only if a measurement
in Windows CI or a disposable virtual machine (never a person's live registry) shows that:
1. the person can add the run's entry to every key on the path, without elevation;
2. PowerShell 7 started with the production token and only those entries runs a `-Command` and an `agora agent report` to the end;
3. the list of `HKCU` keys it opens is the one above, or every addition is named here first;
4. the run cannot read a key below them, and another confined run cannot read them at all.
If (1) fails, neither option is built and a confined Windows agent's hooks stay on the screen: a limit, documented as one.

## Amendment F (Accepted, 2026-12-19, t-10840) — One lasting SID that reads the agents' programs

Status: Accepted, the maintainer, 2026-12-19 ("evet önerine onay", relayed by agent-224, about 00:55); the earlier status was
Proposed. Built as t-10854 (2026-12-19, white/agent-134; see the build note below), before t-6630 (Windows confinement on real agents
and its default), as the recommendation below says.

**Why.** A confined agent named by a bare name reads its program's folder, and an npm shim's one package as a tree (agent-113's option
A, 1852b787d). The tree is granted to the run's own SID: Windows writes an inherited entry on every file at the start and takes it
away at the end. Measured on WHITE (t-10840, release build, a confined `cmd /c exit` with one synthetic package in its read list):

| Files in the package | Start | End |
| --- | --- | --- |
| 2,000 | 0.2–0.3 s | 0.3 s |
| 20,000 | 2.1–2.8 s | 2.1–2.3 s |
| 150,000 | 21 s | 21–30 s |

About 0.14 ms per file each way. WHITE's global npm packages hold 2,000–20,000 files each, and one holds 152,000. A new SID per start
means the walk cannot be skipped: every start writes entries for a SID no file names yet, and every end removes them.

**Proposed: a program readers SID.**
1. **One SID per machine.** The node makes a random SID of the agents' form once, keeps it in an owner-only file in its home, and adds it
   to every confined token's restricting list beside the agent's SID, `Everyone` and `Users` (decision 1, Amendment C). Nothing
   else in Windows grants it anything.
2. **Granted once, kept.** When a confined start needs a program folder or npm package as a tree, the node grants that SID read (an
   inherited entry, as today) unless the folder already carries it, records the folder in an owner-only list, and does not take it
   back at the end. The first start pays the walk; later starts pay nothing. Files an update adds inherit the entry from the folder.
   Files that need writing or listing stay as today. The per-run entries and labels for the worktree, the temp folder and the ancestor
   traverse entries do not change.
3. **What it grants.** Every confined agent may read every folder on the list, not only its own tool's: one agent can read another
   kind's installed program. These are installed programs, not data: a program folder the node refuses today (a root, the home or a
   folder above it, its secret folders, the node's own paths; `program_folder_opened`) is refused for this grant too. A tool that keeps
   a secret in its install folder would expose it to every confined agent; the doctor names each folder on the list, so the owner
   can see what is open.
4. **How it is taken back.** `agora confinement forget-programs` removes the entry from every listed folder (by handle, the folder
   checked to be the one recorded, as Amendment D's recovery does) and empties the list. Uninstalling the node runs it. A folder that
   is gone is dropped from the list. Changing the SID (a new machine identity) takes every grant back first.
5. **The refusal before start** (Amendment B, 4) is unchanged: it never applies to read grants.

**Risk.** The new SID is one more restricting SID in every token. An object that grants it something grants that to every confined
agent, which is the point for program folders and must never happen elsewhere: only the node writes entries for it, only for folders it
resolved as a kind's program, and only read. A process of the user that is not confined can already read all of these folders.

**Size.** The token gains a SID (`winconfine::restricted_token`); the grant path gains a kept kind of entry beside the per-run ones (a
list file, the check that a folder already carries it, the `forget-programs` command, a doctor line); tests on WHITE for the first and a
later start, an update adding files, forget, and another agent's read. About the size of Amendment D's platform step.

**Alternatives.** Keep option A as is and say the cost (a big npm tool starts confined in seconds). Install tools where `Users` may read
(a machine-wide npm prefix): the user's choice, no grant at all; the doctor could suggest it. Grant per kind instead of per machine (one
SID per kind): narrower, but a kind's SID must reach every start of that kind, which needs the same kept list per kind.

**Recommendation: build it before Windows confinement is on by default, not now.** While confinement stays off in every build, no
person pays the walk; when it is turned on, a confined npm tool must not take seconds to start. Until then the measurement stands in the
follow-up.

**Build note (t-10854, 2026-12-19).** Built as written, with these choices (`crates/agora-platform/src/winconfine.rs`, "Amendment F"):
- **What is kept.** `Sandbox::programs`, of `read`: a path-named program's folder and an npm shim's one package, each judged by the
  node's program-folder refusals (`program_folder_opened`). The platform also leaves to the run a tree at, below or above a folder the
  run may write (its worktree, its temp folder), and a tree in a git checkout or holding one directly below it (a project's own
  program, so no project folder is ever kept). A bare-named program's own folder stays read on itself only (`read_here`), per run.
- **A later run** (agent-249's read): a folder any run would write that lies in, or holds, a tree on the list, whoever kept it, refuses
  that start before anything changes (`agent.sandbox_unavailable`, reason `program_folder_overlap`): its worktree would take the tree's
  entry and be read by every confined agent, or it could change the programs they run. The check fails closed: a program readers
  file that cannot be read, or holds a line not understood (never rewritten then), refuses every confined start with the same reason,
  and the doctor names the file (follow-up to cab9bbb88, the advisor's and agent-249's read). A tree that holds or lies in a folder a
  running agent writes (the live ledgers' labelled folders) is not kept either, and a tree whose permissions the user may not change
  (`Program Files`) is never journalled, so it costs no write at each start. A program readers file from a later version with a line this
  one does not know (after a downgrade) therefore refuses every confined start until the file is removed (agent-249's note).
- **Where.** The SID and the list are one owner-only file, `<data>/program-readers`, made at the first confined start that keeps a tree
  (never while confinement is off). Lines: `sid`, then `kept` or `pending`, the folder's volume serial and file ID, and its path.
- **The token.** The SID joins the restricting list (after the agent's SID, before `Everyone` and `Users`) only for a run that reads a
  kept tree; it is in no default DACL, window station, socket, label, ledger or mesh object.
- **Granting.** Under the ledger lock, the folder is opened as itself (no link or junction followed) and held without delete sharing, so
  it cannot be renamed or replaced meanwhile. It is granted again unless the list holds it as `kept` with the same file ID **and** its
  DACL still carries the SID's own inheritable read entry: a grant cut short (`pending`) and a folder that npm replaced by a rename
  (measured: a folder moved in carries no entry) are both granted again at the next start. Files added in place inherit the entry
  (measured). A tree whose permissions the user may not change is left to the run, as before.
- **Taking it back.** `agora confinement forget-programs` refuses while a node's confined agent runs (its reads would go from under
  it), then opens each listed folder as itself and takes the entry off only where the file ID is the one recorded; a folder gone or
  replaced is dropped from the list and left as it is. A folder that npm replaced by a rename keeps the entry on the old object, which
  npm deletes; the list no longer names it. No uninstall step or machine-identity change exists to run it from: the person runs it.
- **Measured on WHITE** (release build, a confined start and end with one synthetic package tree in a scratch folder):

  | Files | The run's own grant: start / end | Kept, first start / end | Kept, later start / end | forget |
  | --- | --- | --- | --- | --- |
  | 2,000 | 190 ms / 188 ms | 200 ms / 2 ms | 3 ms / 2 ms | 189 ms |
  | 20,000 | 2.12–2.16 s / 1.87–1.88 s | 2.07–2.30 s / 2–3 ms | 3–10 ms / 2 ms | 1.89–2.11 s |

  The 10 ms later start includes the check of a later run's write grants against every kept tree (below).
- **What still walks the whole tree.** The first start after an npm update that replaced the package; and every start with a tree whose
  permissions the user may not change, or that holds or lies in a write grant (20,000 files: about 2 s). A file *moved* into a kept tree
  keeps its own permissions, so the agent cannot read it until `forget-programs` and the next start (fails closed, not tested).
- **Tests** (Windows, `program_readers_tests`): a kept tree is granted to the SID and not the run's, is in no ledger, survives the run's
  end, is read by the run and by another agent, takes a file added in place, and is forgotten; the token's restricting list and default
  DACL; a tree inside or holding a write grant is the run's own; a folder replaced by a rename is granted again and forget leaves a
  stranger under the recorded name alone; a pending grant is redone; no file is made without a tree; a program in a git checkout is
  the run's own; a later start writing in or above a kept tree is refused and leaves no ledger; a folder in the tree whose permissions
  the user may not change never takes the entry, and an entry the root took is always listed (measured: `SetNamedSecurityInfoW`
  passes over such a folder and reports success, so a grant refused after the root is written stays `pending` only in theory, which
  the code covers: after any failure the line is dropped only when the root, read through the held handle, carries no entry).
- **On by default: waits for a token change (the maintainer, 2026-12-19, relayed by agent-224; t-6630).** Amendment F was the last
  step this ADR named before the default flips, but the 2026-12-01 review's conditions still do not hold (t-6630, 2026-12-19): the
  libuv fix for a child's pipes under the token (libuv/libuv#5467) is unmerged, so no Node or Bun has it, and a confined Claude Code
  has no shell tool, since neither msys nor PowerShell 7 starts under the token (Amendment E). The maintainer's decision: a confined
  Claude Code without a shell tool is not acceptable as the default, so `ENABLED` stays `false` until a token change (a new amendment)
  lets a shell start. A node whose policy asks for `worktree` keeps being refused before start with its reason. Codex, a native
  program, is measured confined meanwhile (t-6630 S1).

## Revised decision

The review is right: a Low integrity level only protects objects labelled higher, so it is not a path allowlist. This revision
drops it as the mechanism and enforces the **path rules of ADR-0047** with the DACL check instead.

1. **Mechanism: a restricted token with one restricting SID per agent.** The node creates a fresh SID for each agent start and
   builds the agent's token with `CreateRestrictedToken`, restricting SIDs = that SID plus `Everyone` and the `Users` group. Windows
   then grants an access only if *both* the normal check and the restricting check pass. The node adds an ACL entry for the agent's
   SID on exactly the allowed folders. Everything else is writable only if its ACL names `Everyone` or `Users`, which a normal profile
   does not. The token keeps the job object of ADR-0045 and drops all privileges.
2. **Per agent, so a second agent cannot be reached.** Agent B's SID is on B's folders only. A's token has no entry there and the
   restricting check refuses it. This replaces the shared Low label that made every labelled workspace writable by every confined agent.
3. **Reads are narrowed, not closed.** Files readable by `Everyone` or `Users` (the system folders, toolchains in `Program Files`)
   stay readable; files only the user owns (`%USERPROFILE%`, the node's keys, `.ssh`) are refused. This is stronger than "reads open" but is
   not Landlock's explicit read list. The `worktree` policy therefore means, on Windows, *writes only below the allowed folders; reads of
   user-private files refused*. Anything an agent legitimately needs outside (a package cache, `%APPDATA%`) must be listed by the owner
   under the existing `sandbox` allowed-folders line, which receives the same ACL entry. `agora doctor` prints this difference.
4. **Git metadata.** The agent gets write access to its own worktree folder and to that worktree's admin directory
   (`.git/worktrees/<name>`), and **read-only** access to the common Git directory. Writes to the common `config`, `hooks/` and other
   worktrees' admin directories are refused, which closes the escape that matters (a planted hook or config run later by the user).
   Writing objects and refs needs the common `objects/` and `refs/` folders: those two subfolders get write access and nothing above
   them. A commit also appends to the branch's reflog, which `git worktree add` creates under the common `logs/refs/`, so that folder
   is writable as well (clarification found on a real Windows machine; the rest of `logs/` is not). **Residual risk, stated in the threat model:** a confined agent can add objects and move branch refs in the shared repository.
   It cannot rewrite config or hooks, and refs are recoverable from the reflog.
5. **Lifecycle of the ACL entries.** The node records every entry it adds (folder, SID) in its state folder *before* adding it. It
   removes them when the agent stops, when the worktree is removed, and on node start for any record left behind by a crash. A
   removal that fails is retried and reported by `agora doctor`; it never leaves a folder writable to a SID no running token holds,
   because the SID is random and dies with the agent. Inheritance is switched off on the added entries' scope (they are set on the
   allowed folders with inheritance to children, and nowhere above). Handles the node holds are opened without inheritance
   (`bInheritHandles = FALSE` with an explicit handle list), so an agent cannot receive a writable handle it should not have.
6. **Refusal stays the default.** `worktree` and `worktree-offline` keep answering `agent.sandbox_unavailable` on Windows until the
   tests below pass in CI and a revision of this ADR is accepted. `worktree-offline` stays refused on Windows (no network control), as on Linux.
   A volume without ACLs (FAT32, some network shares) also answers `agent.sandbox_unavailable`.
7. **Still not AppContainer**, for the reason in the original decision 4; a restricted token breaks fewer developer tools.

### Acceptance evidence (real Windows CI, not Linux-only logic)
- a confined process writes inside the worktree and is refused outside it (profile, repository root, another folder);
- a second agent's allowed folder is refused to the first, and the reverse;
- the node's key and state files are unreadable and unwritable;
- a child process and a grandchild inherit the same confinement; a process started through a reparse point or junction pointing outside
  is refused;
- the common Git `config` and `hooks/` are not writable, `objects/` and `refs/` are, per decision 4;
- ACL entries are gone after a normal stop, after a killed agent, and after a simulated node crash and restart;
- Microsoft's distinction between integrity and DACL checks (MIC documentation) is why the checks above are DACL-based; a test that only
  shows a Medium-labelled file refusing a write does not count.

### Consequences of the revision
- Windows reaches the same *write* rule as Linux and macOS, with a narrower but not explicit read rule, and says so.
- More node code than the Low-label idea (SID and ACL bookkeeping with crash recovery), all in `agora-platform/src/windows.rs`.
- The shared repository's `objects/` and `refs/` stay reachable to a confined agent (decision 4); this is the one disclosed weakness.

The original proposal (Low integrity level) is retained below for review; it is superseded by the revised proposal above and is not an accepted decision.

## Context
ADR-0047 gave agents OS-level confinement and named, for Windows, "a restricted token with the job object that already exists".
Linux (Landlock) and macOS (Seatbelt) can say "this process may write only below these folders". Windows has no equivalent in a
restricted token: a restricted token limits privileges and group membership, not paths. The mechanisms that do limit writes are
(a) a **low integrity level**, under which a process cannot write to objects labelled medium or higher (nearly everything in the
user's profile) but can write where the label is low, and (b) an **AppContainer**, which denies everything the container's SID has
no ACL entry for. Both need the folders the agent may use to be prepared: a mandatory label for (a), an ACL entry for (b). Until
then Windows machines answer `agent.sandbox_unavailable` and start nothing under a sandbox policy, which is safe but means a Windows
owner cannot use the feature.

## Original proposed decision (changes requested)
1. **Use a low-integrity token (not an AppContainer).** The node starts the agent's process (ConPTY or adapter) with a token whose
   integrity level is Low, inside the job object ADR-0045 already creates. Writes outside Low-labelled folders fail; so do writes
   to the registry's user hive and to other users' processes. Programs that expect a medium token (many CLIs read `%USERPROFILE%`
   freely) keep working because **reads are not restricted**: the Windows profile of `worktree` therefore confines writes only.
2. **Label what the agent may write.** Before the first start under a policy, the node adds a Low mandatory label to the worktree,
   its git folders, the agent's state folder and the temp folder it hands out, and removes the label when the worktree is removed.
   Only these folders are touched, never a parent, and only with the owner's `sandbox` policy line switched on.
3. **Say what it does not stop.** `agora doctor` and the threat model state, for Windows: writes confined, reads open, network open
   (`worktree-offline` is still refused, as on Linux). A machine whose Windows version or file system cannot label (FAT32, some
   network drives) answers `agent.sandbox_unavailable`.
4. **No AppContainer.** Agents are ordinary developer CLIs that read `~/.config`, spawn compilers and open sockets; an AppContainer
   breaks them in ways that are hard to diagnose and would need per-tool capability lists.

## Consequences
- Windows reaches "writes only below the worktree", which is the part of T8 that matters most (an agent overwriting the user's files),
  with a weaker read story than Linux and macOS.
- The node modifies labels (SACL) on its own worktree folders; the change is reversible and limited to folders Agora created.
- Needs a real Windows machine (or CI) to prove: a test that a confined process writes inside the worktree and is refused outside.
- Code lives in `agora-platform/src/windows.rs` behind `confine_command` and `PtyConfig.sandbox`, as for the other systems.

## Alternatives considered
- **Leave Windows unsupported (today):** safe and honest, but the feature is missing on a platform the project supports.
- **AppContainer:** stronger on paper, fragile for the tools agents run (see decision 4).
- **Run agents in WSL or a container:** a different product (a second environment to set up and keep in step) and not the user's own Windows paths.
