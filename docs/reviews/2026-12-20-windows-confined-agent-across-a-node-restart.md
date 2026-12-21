# What keeping a confined Windows agent across a node restart needs (t-11636)

Measured on WHITE (Windows 11 Pro 26300) on 2026-12-20 by agent-134, for
[ADR-0160 Amendment C](../adr/0160-a-confined-agent-starts-without-forking-the-node.md).
The probe was a scratch program outside the repository. Its roles:

- **The "node":** started through `Win32_Process.Create`, so it ran outside any tool's job, with the DACL a normal start gets.
- **The "holder":** started by the node.
- **A later, unrelated "query" process:** started the same way after the node had ended.

Only synthetic SIDs were used (`S-1-9-11636-<pid>`), with the restricted-token recipe of `winconfine::restricted_token`: the agent's
SID, `Everyone` and `Users` restricting, `DISABLE_MAX_PRIVILEGE`, Low integrity. Nothing touched the profile, the registry, a ledger or
a folder's ACL: no grant was made at all. Every process the probe started was ended afterwards.

## Results

| # | What | Result |
|---|---|---|
| T1 | The node makes the restricted token from **its own** token and duplicates it into the holder; the holder calls `CreateProcessAsUserW` with it | **Refused, `ERROR_PRIVILEGE_NOT_HELD` (1314)**. A primary copy the holder makes of it (`DuplicateTokenEx`) is refused the same way. Without `SeAssignPrimaryTokenPrivilege`, a token may be assigned only when it is a restricted version of the caller's own primary token. |
| T1c | The holder makes the same recipe from its own token | Created. |
| T1d | The node opens **the holder's** token (`TOKEN_DUPLICATE \| TOKEN_QUERY \| TOKEN_ASSIGN_PRIMARY \| TOKEN_ADJUST_DEFAULT`), makes the restricted token from it with its own code, and duplicates it into the holder; the holder calls `CreateProcessAsUserW` with it, suspended | **Created** (the third run, the one that had this step). So the node can keep making the token and the holder only assigns it. |
| T2 | The node makes a kill-on-close job, puts a suspended process in it, duplicates the job handle into the holder, closes its own and ends | The process **outlived the node** while the holder held the job; it **ended when the holder ended**. |
| T3 | The node makes a pseudo-console (`CreatePseudoConsole`) and starts a process on it, then ends without `ClosePseudoConsole` | The process was alive 2 s after its start and **ended with the node**: a pseudo-console's clients end with the process that made it. |
| T4 | A confined process (suspended, so alive whatever it would do) is read by the later, unrelated process: `OpenProcess(QUERY_LIMITED)`, `OpenProcessToken(TOKEN_QUERY)`, `TokenRestrictedSids`, `TokenIntegrityLevel` | **Read**: restricting SIDs `[S-1-9-11636-…, S-1-1-0, S-1-5-32-545]`, integrity `0x1000` (Low). A node that takes the agent up can check it. |

**What this does not show:**
- **No confined process ran.** The created ones (T1 control, T1c) ended at once with `0xC0000142`
  (DLL initialisation failed), as a Low, restricted token does without the window station and desktop entries the real start adds
  (`#window`, ADR-0050 option (b)). T1 and T1d measure who may *assign* the token, which is decided at `CreateProcessAsUserW`. A first
  run's unsuspended confined process (T4) ended the same way; the measured T4 is a suspended one.
- **The holder was started by the node.** A real holder was started by an earlier node, as the same user with the same default DACL, so
  T1d's `OpenProcessToken` is expected to pass there too; the build's real run confirms it.
- **AppContainer was not tried.** Making a profile writes to the user's registry and profile, which this machine keeps out of
  probes. It is reasoned in the amendment.

## What the code does today (read, not run)

- **The node starts every confined Windows agent itself.**
  - `CONFINED_START_THROUGH_HOLDER` is false on Windows (`agora-platform/src/lib.rs`), so `HolderSession::confined()` is false and a
    confined launch is `HeldConfined::NotTried`.
  - The holder answers `StartConfined` with `NotHere` there (`crates/agora/src/hold.rs`).
- **`conpty::start_terminal`** builds the `Confinement` (grants, ledger, token) in the calling process, makes the pseudo-console and
  the named kill-on-close job (ADR-0197's build note, t-11529), and grants the hook settings file while the process is suspended and
  alone in its job (ADR-0050 Amendment D).
- **Both records that keep grants alive name the node.**
  - The ACL ledger's first line is `#owner <pid> <start>` of the process that made it (`owner_line`). `recover_in`, run at every node
    start (`recover_sandbox_leftovers`), takes back the grants of any ledger whose owner is gone, and `line_in_use_elsewhere` counts a
    shared line only for ledgers whose owner lives.
  - The hook-grant journal records `holder: (std::process::id(), start)`, the node, and `sweep_hook_grants` takes a record back once
    that process is gone.
  - So a confined agent kept past its node would lose its folder, window-station and hook-file entries at the next node's start, even
    if its process were kept.
- **Windows confinement is switched off** (`winconfine::ENABLED = false`, `AGORA_WINDOWS_CONFINEMENT=1` for one run), because the
  real-agent review of 2026-12-01 found that it does not hold yet for Claude Code, Codex and WrongStack (ADR-0050's status line). Today
  no Windows agent is confined unless that variable is set.

## Step 0 (2026-12-20)

ADR-0160 Amendment C's decision 8, run after the maintainer accepted the amendment. It was run on WHITE with the person's yes for the
window-station and desktop entries: Agora's real confined start adds the same entries, and they were removed afterwards.

**Method.** A scratch probe outside the repository, started through `Win32_Process.Create`, played two roles.

- **As the node:**
  - granted a scratch write set to a synthetic SID: a self-grant of `WRITE_OWNER` (the ledger's `#wo`), an inherited Low label, and the
    SID's entry;
  - added the SID's entries on its window station (`WinSta0`, `0x20060`) and desktop (`Default`, `0x83`);
  - started the holder;
  - made the restricted token from the holder's own token and handed it over.
- **As the holder:**
  - made a kill-on-close job under a random name that had to be new, and a pseudo-console of its own;
  - created `cmd` in that job (`PROC_THREAD_ATTRIBUTE_JOB_LIST`) and suspended, with the pulled token and the write set as its folder;
  - duplicated the process and job handles into the node.
- **The node checked the suspended process** through those handles, then wrote `Keep`. The holder resumed the process on it.
- **Cleanup**, a separate step that runs whatever happens, revoked the window-station, desktop and write-set entries.

**Results.**

| Check (decision 2) | Result |
|---|---|
| Restricting SIDs exactly the planned ones | ok |
| Integrity Low | ok |
| User, logon session and session id are the node's | ok |
| Normal groups are the node's (the integrity entry aside: `S-1-16-*` is Low here by design) | ok |
| In the job the holder handed over; kill-on-close, no breakaway; one process in it | ok |

- **The program ran.** After `Keep` it ran and exited with its own code (7).
- **Inside its write set** it wrote `ok.txt` ("inside").
- **Outside it** the write was refused: no `bad.txt`, and the program's error was "Access is denied.".
- **Cleanup** revoked everything: window station 0, desktop 0, write set 0. No process was left.

**The fail-closed path was seen on the way.** A first run compared the normal groups with the integrity entry included, so that check
failed. The node sent no `Keep`, the holder ended the suspended process when its wait ran out, and cleanup took every entry back. The
same first run's Low label was refused (access denied) until the self-grant came first, as `winconfine` does it.

**Still not proved** (Amendment C, "Not proved yet"):
- a holder started by an earlier node, not by the probe's node;
- the node's hook grant for a process and job the holder made;
- a node restart with the agent kept. That is the build's real run.

## Step D (2026-12-21)

The card's real run, on WHITE with the person's yes (t-11636). It is the build's real run of a node restart with a kept confined agent.

**Method.** A harness started by `Win32_Process.Create` (outside any tool's job) ran two real node processes one after the other.
- **Scratch only:** one home under `%TEMP%`, `LOCALAPPDATA` pointed into it (so the ACL ledgers are its own), binaries copied there,
  `sandbox = worktree`, and `AGORA_WINDOWS_CONFINEMENT=1`. The kind was a `cmd` one-liner in a terminal: it writes inside its folder
  and outside it, waits for a line, then writes both again. The machine's own node and its agents were not touched.
- **Node 1:** `agora supervise node`, then `agora agent start`. Then `agora down` without `--agents`, as an update stops the node.
- **Node 2:** a new `agora supervise node` on the same home. The harness typed a line through it, then stopped the agent, then
  `agora down --agents`.
- **Read from outside the node:** the agent's parent, token (restricted, integrity) and job, the window station's and desktop's
  entries, and the ACL ledger folder, at every stage.
- **A control** with the binary before the flip, and a backstop that ends whatever the run started, by recorded pid.

**Results**, the flipped binary with the fix:

| Stage | Seen |
|---|---|
| Node 1 runs | the agent is the holder's child; restricted, Low, in a job; its write inside works, outside is refused; one entry on `WinSta0` and on `Default`, one ACL ledger |
| No node | node 1 and its supervisor are gone; the agent and the holder run on; the entries and the ledger stay |
| Node 2 runs | the same agent process, taken up as confined (the check passed with the same SID); its second write inside works, outside is refused |
| Agent stopped | the window station and desktop are back to their entries before the run, and the ledger is gone (node 2 took them back) |
| All down | nothing of the run is left; the backstop ended nothing |

**The control** (`KEPT_START` false): the agent is node 1's own child, confined the same way, and ends with node 1. Its grants are
taken back then.

**Found and fixed.** Before the fix, node 2 took the agent up as unconfined ("its confinement does not check out"), though every check
passed: the take-up kept the agent only through the supervisor's holder, and a node start takes its held agents up before it sets that
holder (the order the sweep's soundness relies on). The take-up now keeps it with the hub it takes up from. The agent ran on confined
by its token either way; it was the node that called it unconfined, and its grants then waited for the next node start, which took them
back (seen).

**What changes for `agora down`.** A confined agent the holder keeps outlives a plain `agora down` with its permissions, as any kept
agent does. Ended by `agora down --agents`, its permissions are taken back at the next node start (decision 4: the holder's end is the
job's end), not by the stop as for a confined agent the node runs itself (`front_door`'s test, turned with the switch).

**Seen on the way.** `WinSta0` and `Default` already held an entry for a SID no ledger names, before the first run (follow-ups).

**Still not proved** (Amendment C, "Not proved yet"):
- the node's hook grant for a process and job the holder made (the run's kind had no hooks);
- a real Claude Code under confinement, and a tool that moved its folder since its launch (follow-ups).
