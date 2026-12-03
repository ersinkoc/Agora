# Updating machines from their hub: the rehearsal (ADR-0019 Amendment A, t-645 step 5, M7.8)

Date: 2026-12-02

Machine: blackview, Linux 7.0.0-44-generic (x86_64), Node v24.23.0, Chromium 1248 (playwright-core). Debug builds: the nodes start on
0.3.50, the tree of the commit that adds this record (`main` at 15c742076 with the rehearsal's override of the random wait and the
scripts); the hub and the good release are 0.3.52, made by `scripts/e2e-node-update-build.sh` from a plain clone of 15c742076 (they need
no override). No release was cut and nothing of this machine's own Agora was touched: every file lived under a temporary folder in
`~/.cache` (`TMPDIR`), removed at the end, with no process left (checked after each run).

**Result: green, 14 of 14 checks, in each of five runs.** Three were timed: 78 s, 78 s and 75 s (the update by policy waits for the
node's first look, a minute after its start). Windows: green as well (WHITE, below). macOS: not run yet.

## Windows (WHITE)

Machine: WHITE, Windows 11 Pro 26H2 (build 26300.10075, x86_64), Node v26.13.0, Chromium 156.0.8078.4 (Playwright's chromium-1248),
Git for Windows' `ssh-keygen`. Debug builds of `main` at 6fb490a54 from a plain clone: the nodes start on 0.3.50, the hub and the good
release are 0.3.52 from `scripts/e2e-node-update-build.sh` (run in Git Bash). The rehearsal ran through `Win32_Process.Create`, outside
the job of the tool that started it, which ends every process on close and allows no break-away, so the node's agent keeper ran as on
a real machine. `TEMP`/`TMP` pointed at a folder outside the system temp (on Windows `os.tmpdir()` reads those, not `TMPDIR`). Nothing
of the machine's own node (`white`, 0.3.50) or home was touched; the temporary folder was empty and no process of the rehearsal was
left after each run.

**Result: green, 14 of 14 checks, in each of two runs: 76 s and 74 s.** The Windows points held: the bad release is `whoami.exe`,
which ends at once, and the supervisor put 0.3.50 back and recorded `0.3.51 <SHA-256>` in `update-failed`; the programs keep their
`.exe` names through each swap (`<home>\bin\agora.exe`, checked by version after each); `COMPUTERNAME` and `HOSTNAME` are set per
node (`rehearsal-alpha`, `rehearsal-beta`), though the script's pick of a machine by that name in the start dialog is not a hard check;
and each fake agent answered after the put-back, the update from the window and the update by policy, so the agent keeper held it
across every restart of its node. No fix was needed.

## What it does (`scripts/e2e-node-update.mjs`)

- **A test release key** (`ssh-keygen -t ed25519`), pinned by the hub (`<hub dir>/release-key`) and by each node
  (`<AGORA_HOME>/release-key`) in place of the program's own.
- **Two releases** as the release workflow publishes them, in a folder reached with `file://` (`--release-url`): the manifest (keys in
  their order, `published_ms` two hours ago), its signature (`ssh-keygen -Y sign -n agora-release-manifest`) and the program. The bad one
  (0.3.51) is a program that ends at once (`true`; `whoami.exe` on Windows), so its node never says it started. The good one (0.3.52)
  is this code stamped two patch versions higher.
- **A hub of its own** on 0.3.52 (it never offers a release newer than itself), keeping the releases with `agora hub releases add`.
- **Two nodes** under `agora supervise node`, each with its own home, front-door file (`machine.toml`, role `node`), program copy (what
  an update replaces), project and fake chat agent (`agora-fake-agent --adapter`), enrolled with `agora node enroll` and trusting the
  window's device with `agora node trust`.
- **The window**, signed in as the owner in headless Chromium, does what a person does.

## The checks, in order

| Step | Check | Result |
| --- | --- | --- |
| setup | the hub keeps 0.3.51, checked under the test key | pass |
| setup | a fake agent runs on alpha (it says the prompt back) | pass |
| (b) | from the window, "Update to 0.3.51": the dialog says 0.3.51 did not start and the machine went back | pass |
| (b) | alpha's `data/update-failed` holds `0.3.51 <its SHA-256>` | pass |
| (b) | alpha's program is 0.3.50 again | pass |
| (b) | alpha's agent answers after the put-back | pass |
| (a) | after `agora hub releases add 0.3.52`, from the window, "Update to 0.3.52": "The machine runs 0.3.52 now." | pass |
| (a) | alpha's program is 0.3.52 | pass |
| (a) | alpha's agent answers after the update | pass |
| (c) | a second machine, beta, with `update.auto = stable` in its policy file, and its fake agent | pass |
| (c) | beta takes 0.3.52 by itself; `agora status`: "updates itself from its hub (update.auto = stable)" | pass |
| (c) | `agora status`: "last update by itself: 0.3.52" | pass |
| (c) | beta's card in the window: "Updated itself to 0.3.52." | pass |
| (c) | beta's agent answers after its update by itself | pass |

The put-back in (b) came from the supervisor (the new program ended before it said it started), was recorded by it in `update-failed`,
and was said by the program put back (`put_back` from the node's own `data/update-pending`, 7d6e0c7b6), which is how the window
learned it. Beta (c) joined only after 0.3.52 was on the hub, so its policy could not pick the bad release first (it would have taken
it, been put back, and passed it over at its next look).

## What the rehearsal needed

- **The random wait** before a policy update (up to 30 minutes) is shortened for the rehearsal with
  `AGORA_UPDATE_AUTO_JITTER_MAX_SECS=5`: it can only lower the wait, never raise it (`agora_node::updates::jitter_max`). The one-hour soak
  is not shortened in code: the releases' signed `published_ms` is two hours in the past. The first look is a minute after the node
  starts, as on a real machine.
- Nothing else broke: no fix was needed in the update path itself.

## How to run it

```sh
scripts/e2e-node-update-build.sh            # this checkout's agora, agora-fake-agent and web assets, and the same code at +0.0.2
TMPDIR=<a folder off /tmp> AGORA_NEW_BINARY=<the printed path> PW_DIR=<dir with playwright-core> node scripts/e2e-node-update.mjs
```

The build script makes the newer program from a plain clone of `HEAD` with a target folder of its own (a full build, minutes), so it
is not added to the by-hand CI workflows: run it before a release that changes the update path, on each system.

## macOS (mac/agent-40, 2026-12-02)

Apple M4 (arm64), macOS 27.2.1, target `aarch64-apple-darwin`, at 6fb490a54 in a plain clone, with `TMPDIR` under
`~/Library/Caches` and Chrome 158 as the window. Disposable state only (the Mac's own node and homes untouched).

- **Result: PASS, 14 of 14, twice** (85 s and 83 s for the rehearsal; the build script took 56 s with a warm cargo cache).
  (b) the bad 0.3.51 (`/usr/bin/true`) was put back, `update-failed` held it with its SHA-256, the program was 0.3.50 again;
  (a) 0.3.52 from the window; (c) beta took 0.3.52 by itself under `update.auto = stable`, and `agora status` and its card said so.
  The fake agent survived every swap on both machines.
- **Ad hoc signing:** the programs swapped in are cargo's own `adhoc,linker-signed` builds (no Team ID), as the releases are; each
  swap started and ran, with no Gatekeeper or quarantine refusal (the copies are made by a process, so they carry no quarantine).
- **Local Network:** not exercised. The rehearsal's hub listens on `127.0.0.1` and the nodes dial `localhost`, which macOS exempts from
  the Local Network permission, so no prompt could appear here. Whether an ad hoc program swapped in asks again on a LAN hub address is
  only answered by the real update (step 5's "one real update per OS"); on this Mac the live node reaches its hub over Tailscale, where
  0.3.47, 0.3.49 and 0.3.50 asked nothing.
- **The build script does not build the fake agent:** `cargo build -p agora --bin agora -p agora-fake-agent` applies `--bin agora` to
  both packages, so `agora-fake-agent` is never built, and the rehearsal stops at once with `missing target/debug/agora-fake-agent`
  in a fresh clone (a target folder that already holds one hides it). Here it was built by hand (`cargo build -p agora-fake-agent`)
  before the run; the script needs `--bin agora-fake-agent` as well (reported to blackview, not changed here).

## The first real update: 0.3.51 on macOS (mac/agent-40, 2026-12-03, M7.8)

The live mac node (launchd `agora-node`, `~/.agora-lan`, hub `wss://blackview:7444` over Tailscale) on the maintainer's word, relayed by
agent-113. Apple M4, macOS 27.2.1.

- `agora update --version 0.3.51 --release-key <docs/security/release-key.pub>` verified the signed release and printed its Local
  Network note. The installed program's SHA-256 matched the release's `agora-aarch64-apple-darwin.sha256` (`fa6eb384…69df`).
- One `launchctl kickstart -k gui/$UID/agora-node`. The node ran 0.3.51 and was connected 11 s later (TCP to :7444 established).
- Both running agents (a Claude Code and a Codex session) were kept. For the first ~18 s `agora status` said "agents still running
  without the node: 2"; then the node took them back from the holder. The Codex agent was resumed with its kind's "carry on" message.
- **Local Network was lost again.** The hub link does not need it (Tailscale), but after the swap the new program's LAN connections
  failed with `os error 65`, and `agora join <lan-ip>:7443` printed `join-dial-refused-macos`. Processes still running the older program
  under the holder lost LAN access too, so macOS keyed the decision to the program's path and the swap reset it. No prompt was seen
  for a program run by launchd. The day before, toggling the `agora` entries in Settings did not clear a stale decision. What worked
  was removing the entries and restarting the Mac (now in `docs/getting-started.md`). Until a release is signed with a Team ID
  (M4.2), expect this after every update of a Mac that reaches its hub or peers over the LAN.
- Recheck (2026-12-03 03:07): the maintainer allowed `agora` in Settings after the update, and the node was restarted once more
  (03:06, both agents kept). The LAN was still refused (`os error 65`) for the new program and for the processes under the holder. So
  allowing the entry again without removing it and restarting the Mac does not help either.
