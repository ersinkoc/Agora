# Review debt: merged pull requests without a recorded review (M1.5, t-581)

Date: 2026-12-01

Roadmap line: M1.5 *Review debt*, "Codex reviews still owed on merged PRs: list them, review, follow-up PRs for findings". Reviewed against
current `main`, not the old diffs: much of that code has been rewritten since. Areas 1-6 by linux/agent-86 (t-581), areas 7-8 by
gmktec (t-582).

## Method

1. **Every merged pull request** (#1-#1258, 1026 of them; all merged before the move to `main` only on 2026-11-26) with its body,
   comments, files and commits, read in bulk from GitHub's API (no per-PR calls). GitHub reviews were never used (`review:none` matches
   all 1026), and the comms history was cleared, so what the pull requests and the repository say is the whole record: the list below
   is an upper bound.
2. **Reviewed** means one of: a comment (not a bot's) recording a verdict or findings ("standing in for Codex", a Codex cross-review,
   an independent review or audit, a subagent's APPROVE or CHANGES NEEDED, CLEAR, LGTM, P1-P3 fixed); a body that says it fixes the
   findings of a review; "(Codex review)" or "security review" in the PR's own commit messages; or "review of #N" in any commit
   message or code comment, which counts for #N. A review that was only asked for does not count. 265 pull requests are reviewed this
   way; **761 have no recorded review**.
3. **Risk** follows AGENTS.md (auth, approvals, mesh, networking, hot paths, confinement), with process trees and file deletion and
   agent install (downloads, archives, signatures) added. 309 of the 761 touched a file of those areas.
4. **What survives:** `git blame -w` of 379 source files on `main` (code lines only, inline tests cut), each commit mapped to its pull
   request by the PR's own commit ids (the merge commit, or a first-parent walk, only for squash and rebase merges). Lines that an
   evidence-audit round or a review note covered after the PR merged (86 ledger scopes, by date) are taken off.
5. **Left: about 9.9k lines in 79 files.** Each file is read whole on `main`, guided by those lines. A finding gets a test seen
   failing first and a fix on a review branch; a file with no finding is listed below as read.

## Findings

- **F1** (install, Windows): a registry adapter package's file name with a drive or a stream (`C:/...`, `C:x`, `run:s`) was accepted,
  and `agora adapter install` joins it to the package folder, which a drive path replaces: the file landed wherever it named.
  Fixed in 866ed8e7 (a colon is refused everywhere; the test fails on the old reader on every system).
- **F2** (network, supply chain): a release signature binds the bytes, not the version, so a release host could serve an older signed
  program under a newer tag and `agora update` or `hub ssh install` would install it. Fixed in 137d6cf7 (the download must say it is
  the version it was fetched as; threat model T93); the signed release manifest is a follow-up for the ADR-0019 amendment.
- **F3** (network, auth): `hub ssh install` put the one-time enrollment code on a command line, readable by every user of either
  machine, who could enroll a machine of theirs first. Fixed in 832db3cb (the code travels on stdin, `node enroll --code -`).

- **G012** (files, mesh): a held folder no longer blocked a write to `src/a?.rs`: G007 had put the glob refusal into the lease
  table's shared normalisation. Fixed in d94c4f1e (only taking a lease refuses a glob).
- **G013** (node, durable events): an event append that failed part way (a full disk) left its partial record, so every later event
  was replayed from the wrong offset and lost. Fix under review on review/gmktec-event-buffer.
- **kill_process_tree** (process trees): a child collected by a plain `try_wait` still had its old group number signalled. Fix under
  review on review/gmktec-kill-tree (a static trace: the pid-reuse race needs root to reproduce).
- **W1-W6** (Windows, static, for white/agent-73): see the area 7 and 8 rows and `docs/backlog/follow-ups.md`; W1 (a resize after the
  pseudo-console was closed) is a use-after-free and was checked in the code; fixed in 1f8b7059 (`conpty.rs`: the handle behind a lock,
  `None` once closed; `a_resize_after_the_console_closed_never_uses_it`).

Follow-ups (in `docs/backlog/follow-ups.md`): the signed release manifest, case-insensitive lease paths, Windows reserved names in
adapter packages.

**Areas 1-6 are done** (linux, t-581): every file read on `main`, three findings, all fixed. Areas 7-8 are gmktec's (t-582).

## Files

Surviving lines are code lines of never-reviewed pull requests not covered by a later audit; the PRs are the ones those lines come
from (most lines first).

### 1. Approvals

| File | Lines | From | Result |
|---|---|---|---|
| `crates/agora-adapters/src/inject.rs` | 134 | #70, #150 | read, no findings (with write_in_worktree) |
| `apps/web/src/net/approval.ts` | 103 | #90, #409, #443, #1047 | read, no findings |
| `apps/web/src/net/pairing.ts` | 98 | #709 | read, no findings |
| `apps/web/src/net/grant.ts` | 63 | #147, #861 | read, no findings |
| `crates/agora-node/src/grants.rs` | 4 | #771 | read (4 lines), no findings |
| `crates/agora-node/src/approvals.rs` | 1 | #1188 | read, no findings (its handoff and answered-request code is #1190's, security-reviewed per its comments) |
| `crates/agora-hub/src/dispatch.rs` | 1 | #1155 | read, no findings |

### 2. Auth

| File | Lines | From | Result |
|---|---|---|---|
| `crates/agora/src/trustcli.rs` | 274 | #443, #1235 | read, no findings |
| `crates/agora-hub/src/session.rs` | 142 | #41, #381, #842, #420 ... | read, no findings |
| `crates/agora-hub/src/scope.rs` | 132 | #1088, #771, #1095 | read, no findings (with the node's AgentLaunch exact-path check and named_node) |
| `apps/web/src/net/devices.ts` | 110 | #443, #1188 | read, no findings |
| `apps/web/src/net/passkey.ts` | 90 | #99, #1188, #459 | read, no findings |
| `crates/agora-hub/src/tls.rs` | 89 | #49, #710, #78, #780 | read, no findings |
| `crates/agora-hub/src/metrics_token.rs` | 46 | #1188 | read, no findings |
| `crates/agora-hub/src/password.rs` | 39 | #1034, #1188 | read, no findings |
| `crates/agora-node/src/pairing_client.rs` | 34 | #1188, #1168, #1174 | read, no findings |
| `crates/agora-hub/src/signin.rs` | 22 | #1188, #986 | read (22 lines), no findings |
| `crates/agora-hub/src/enroll.rs` | 21 | #1188, #986 | read (21 lines), no findings |
| `crates/agora-hub/src/ca.rs` | 20 | #780 | read (20 lines), no findings |
| `crates/agora-hub/src/passkey.rs` | 6 | #1188 | read (6 lines), no findings |
| `crates/agora/src/joincmd.rs` | 1 | #1235 | read (1 line), no findings |
| `apps/web/src/net/session.ts` | 1 | #1188 | read (1 line), no findings |
| `crates/agora/src/paircmd.rs` | 1 | #1235 | read, no findings |

### 3. Install

| File | Lines | From | Result |
|---|---|---|---|
| `crates/agora-adapters/src/agent_packages.rs` | 661 | #868 | read, no findings |
| `crates/agora-adapters/src/package.rs` | 169 | #185, #186 | **finding F1** (Windows drive/stream names escape the package folder), fixed on review/agent86-t581-install |
| `crates/agora-hub/src/audit.rs` | 116 | #208, #397, #210 | read, no findings |
| `crates/agora-adapters/src/agent_install.rs` | 54 | #1078, #1167 | read, no findings |
| `crates/agora-hub/src/store.rs` | 27 | #780, #986 | read (27 lines), no findings |
| `crates/agora-adapters/src/host.rs` | 1 | #1169 | read (1 line), no findings |

### 4. Confinement

| File | Lines | From | Result |
|---|---|---|---|
| `crates/agora-platform/src/confined.rs` | 613 | #807, #1078 | read (Unix and Windows parts), no findings; residual: on Unix `remove_owned`/`rename_over` compare the name with the handle and then act by name, a window only another writer of the same private folder could use |
| `crates/agora-platform/src/winconfine.rs` | 260 | #229, #1258, #249, #308 | read (Windows; not run here), no findings |
| `crates/agora-platform/src/linux.rs` | 124 | #1165, #774 | read, no findings |
| `crates/agora-node/src/sandbox.rs` | 59 | #1118, #1165, #1217, #1024 | read, no findings |
| `crates/agora-node/src/spawn.rs` | 9 | #1164 | read (9 lines), no findings (`carries_marker` keeps zero-width characters, as the screen rules do) |

### 5. Mesh

| File | Lines | From | Result |
|---|---|---|---|
| `crates/agora-hub/src/deliver.rs` | 429 | #1188, #100, #103 | read, no findings |
| `crates/agora-mesh/src/awareness.rs` | 274 | #458 | read, no findings |
| `crates/agora-core/src/lease.rs` | 124 | #6, #1188, #271, #24 ... | read, no findings; follow-up: paths compare case-sensitively, so on a case-insensitive host `Src/x` and `src/x` do not overlap |
| `crates/agora-mesh/src/dispatch.rs` | 86 | #859 | read, no findings |
| `crates/agora-mesh/src/broker.rs` | 84 | #859, #762, #1188 | read, no findings |
| `crates/agora-mesh/src/mcp.rs` | 18 | #1188 | read (18 lines), no findings |
| `crates/agora-mesh/src/lib.rs` | 4 | #859, #458, #68, #65 | read (4 lines), no findings |

### 6. Network

| File | Lines | From | Result |
|---|---|---|---|
| `crates/agora-hub/src/ssh_install.rs` | 206 | #141, #151 | **finding F3** (the enrollment code on a command line), fixed on review/agent86-t581-network; also F2 |
| `crates/agora/src/update.rs` | 188 | #182, #952, #603 | **finding F2** (design): a release signature binds bytes, not the version, so a release host can roll a machine back to an older signed build; for the maintainer with the ADR-0019 amendment |
| `crates/agora-hub/src/ssh.rs` | 188 | #104 | read, no findings |
| `crates/agora-hub/src/notify.rs` | 184 | #55, #100, #1188 | read, no findings |
| `crates/agora-node/src/uplink.rs` | 147 | #59, #381, #152, #387 ... | read, no findings |
| `crates/agora-hub/src/notifier.rs` | 104 | #100, #197, #484 | read, no findings |
| `crates/agora-hub/src/router.rs` | 91 | #1188, #1155, #771, #780 | read, no findings |
| `crates/agora/src/frontdoor.rs` | 56 | #761, #1235, #1247 | read, no findings |
| `crates/agora-desktop-tunnel/src/lib.rs` | 33 | #1188, #832 | read, no findings |
| `crates/agora-node/src/uplink_client.rs` | 27 | #1155, #1188, #785 | read (27 lines), no findings (secret redaction is t-580's) |
| `crates/agora-node/src/holder_link.rs` | 24 | #1085, #982, #1079 | read (24 lines), no findings |
| `crates/agora-protocol/src/frame.rs` | 3 | #761 | read (3 lines), no findings |
| `crates/agora-protocol/src/handshake.rs` | 2 | #1155, #1139 | read (2 lines), no findings |
| `crates/agora-hub/src/transport.rs` | 1 | #78 | read (1 line), no findings |

### 7. Process trees and files

| File | Lines | From | Result |
|---|---|---|---|
| `crates/agora-node/src/git.rs` | 647 | #1217, #18, #316, #310 ... | read: worktree removal (`keeps_work` and ADR-0064's ignored rule before `--force`), `put_back`, the pinning (`pin`, `links_hold`, `with_links`, `read_link_file`); no findings |
| `crates/agora-platform/src/winproc.rs` | 234 | #463, #192, #461, #590 | read statically (a review agent; no Windows here): W5 (low): the log and NUL handles made inheritable without std's spawn lock (narrow: one call's length; not fixed, why in follow-ups); pid-reuse handling sound. For white/agent-73 (follow-ups) |
| `crates/agora-platform/src/windows.rs` | 185 | #190, #331, #318, #1078 ... | read statically: W3 (medium, with conpty.rs): a bare program name found on the child's PATH but started by `CreateProcessW` searching the caller's (fixed in 8cb4631c: started by its full path, `windows::exe_path`); W6 (low, speculative): a pipe re-created without `FILE_FLAG_FIRST_PIPE_INSTANCE` after a failed connect (fixed in f062e868: the replacement is made before the failed instance closes). For white/agent-73 |
| `crates/agora/src/hold.rs` | 181 | #1079, #1254, #1191, #982 | read: `admit_by_lock`, `end_agents` (a held agent's `signal` checks its exit first), run and cleanup; no findings |
| `crates/agora-platform/src/macservice.rs` | 168 | #562 | read statically, no findings |
| `crates/agora-node/src/files.rs` | 131 | #807, #1001 | read: `write_with` (confined opens, real path checked again, temp file and rename); G012 found here: a regression of G007 in the lease check, fixed in d94c4f1e |
| `crates/agora-platform/src/winservice.rs` | 42 | #579 | read statically, no findings |
| `crates/agora-node/src/session_files.rs` | 34 | #807 | read, no findings (reads only, under the manifest's `{home}` globs) |
| `crates/agora-platform/src/unixhold.rs` | 17 | #1085 | read (`hung_up`), no findings |
| `crates/agora-node/src/holder.rs` | 11 | #961 | read (`ended_after`), no findings |
| `crates/agora-platform/src/unix.rs` | 4 | #1001, #952 | read, no findings. Beside it (lib.rs, tailscale.rs): `kill_process_tree` signalled a collected child's old group number; fix on review/gmktec-kill-tree (e30bc813; the pid-reuse race itself cannot be reproduced without root: a static trace) |

### 8. Hot paths

| File | Lines | From | Result |
|---|---|---|---|
| `crates/agora-tui/src/render.rs` | 564 | #411, #175, #409, #178 ... | read (a review agent, checked here): C5 (low): `render_chat_foot` can give more lines than `rows` in a short pane, cutting the typed line (follow-ups) |
| `crates/agora-platform/src/conpty.rs` | 394 | #191, #229, #832, #306 ... | read statically: W1 (high, verified in the code): `resize` after `ClosePseudoConsole` is a use-after-free (fixed in 1f8b7059); W2 (medium): the job is assigned after the process runs (not suspended; fixed in 3a016152, created suspended, then put in its job, then resumed); W4 (low): kill skipped once the root exited (fixed in 17ca0543: a job is always ended). For white/agent-73 (follow-ups) |
| `crates/agora-node/src/event_buffer.rs` | 319 | #28, #420, #152, #376 ... | G013: an append that failed part way lost every later event; fix on review/gmktec-event-buffer (f7b61eb5). C2 (numbering below the hub's ack after a power loss), C3, C4: follow-ups |
| `crates/agora-hub/src/projection.rs` | 274 | #1095, #781, #1100, #1239 ... | read (a review agent), no findings |
| `crates/agora-vt/src/conformance.rs` | 247 | #17, #340, #525, #362 ... | read in t-464's two rounds (ledgers), no findings |
| `crates/agora-vt/src/alacritty.rs` | 193 | #17, #1253, #340, #362 ... | read in t-464 (G003 fixed in d45cd287) |
| `crates/agora-vt/src/lib.rs` | 155 | #17, #346, #340, #525 ... | read in t-464 (G003's `settle`) |
| `crates/agora-node/src/terminal.rs` | 103 | #1253, #761, #1176, #1171 | read in t-464 (G003), no further findings |
| `crates/agora-tui/src/pane.rs` | 62 | #1222, #433 | read (a review agent), no findings |
| `crates/agora-node/src/coalesce.rs` | 45 | #29 | read, no findings |
| `crates/agora-adapters/src/pacer.rs` | 36 | #25 | read, no findings |
| `crates/agora-tui/src/termio.rs` | 34 | #1188 | read (a review agent), no findings |
| `crates/agora-adapters/src/rules.rs` | 27 | #1161 | read in t-570 (G005 fixed in 11e74112) |

## The pull requests without a recorded review

Touching a risky area (309):

- #6 feat(core): domain model v0 (P1-09)
- #9 feat(protocol): envelope and framing (P1-03)
- #10 feat(protocol): handshake and capability negotiation (P1-04)
- #14 feat(protocol): adapter protocol messages and JSON-RPC envelope (P1-08)
- #16 feat(platform): Unix PTY spawn, I/O, resize, kill (P2-01)
- #17 feat(vt): Terminal trait, alacritty backend, conformance suite (P2-03)
- #18 feat(node): git checkouts, worktrees, status, diff (P2-06)
- #20 feat(platform): process inspection (P2-02)
- #21 feat(node): terminal actor (P2-05)
- #23 fix(platform): Pty drop hangs on macOS when output is unread
- #24 feat(node): files — list, read, write, watch (P2-07)
- #25 feat(adapters): L1 manifest engine (P2-08)
- #27 feat(node): agent supervision (P2-10)
- #28 feat(node): durable event buffer (P2-11)
- #29 feat(node,platform): resource limits (P2-13)
- #32 feat(platform): local sockets and raw tty for the local CLI (P2-14a)
- #33 feat(node): terminal output subscriptions (P2-14b)
- #35 feat(node,cli): local control — node run, agent start/stop, terminal attach (P2-14)
- #36 feat(bench,node,platform): footprint measurement and idle-cost fix (P2-15)
- #41 feat(hub): node session state machine
- #42 feat(hub): WebSocket transport (P3-03)
- #43 feat(hub): event projection (P3-07)
- #47 feat(hub): certificate authority for device enrollment
- #48 feat(hub): enrollment codes, device registry, revocation
- #49 feat(hub): mTLS acceptor and node identity from the certificate
- #53 fix(hub): transport oversize test hung on macOS
- #55 feat(hub): notification routing rules
- #58 feat(node): emit node, checkout, workspace, terminal and resource events
- #59 feat(node,hub): node uplink and hub-wide ids
- #61 feat(hub): hub core (store + view + fan-out)
- #63 feat(node): approvals enforced on the node
- #65 feat(mesh): mesh broker logic
- #68 feat(mesh): MCP server logic and error codes
- #69 feat(node,cli): node-local mesh endpoints
- #70 feat(node,adapters): [mcp] injection
- #71 feat(node,adapters): adapter-driven agents
- #72 feat(node): approvals queue wired to adapter agents
- #76 feat: schema for ADR-0025/26/27 and agora agent list
- #77 feat(node): P256Verifier (ADR-0028)
- #78 feat(hub): network service (nodes, clients, enrollment) over WS and mTLS
- #79 feat(node): dial the hub over mTLS and stream events
- #80 feat(cli): hub run/code, node enroll; nodes connect on their own
- #81 feat(hub): serve the web app on the WebSocket port; browsers pass the token as a subprotocol (P3-10)
- #85 feat(cli): the hub serves the web app embedded in the binary; release builds it first (P3-10)
- #86 feat(node): trusted devices from the owner's file; agora node trust (approvals can now be answered)
- #87 feat(node): crashed adapters restart with backoff and resume their session
- #88 feat(hub,node): route client commands to the owning node (ADR-0029, P3-08)
- #89 claude/p3 09 terminal relay
- #93 feat(hub,web): sign in with a one-time code for a 12-hour session instead of a static token in the URL (P3-08)
- #96 claude/p3 14 agent kinds
- #99 feat(hub,web): passkey sign-in (WebAuthn ES256, ADR-0015)
- #100 feat(hub): deliver notifications to ntfy and webhooks (P3-13)
- #103 feat(hub,web): usage.report and cost estimates (P3-13, ADR-0033)
- #104 feat(hub): SSH reverse tunnels for SSH-only machines (P3-12, ADR-0032)
- #105 feat(mesh,hub,node): messages between agents on different nodes (ADR-0031)
- #106 feat(node): mesh.remote policy (ADR-0031)
- #109 fix: found in a real browser (codes, typing order, project names)
- #110 fix: found in a real browser (terminal height, keystroke speed, light theme)
- #118 feat(node,web): git.status and git.diff on the node; diff viewer in the console
- #119 feat(node,web): files.list and files.read on the node; file browser in the console
- #123 feat: prompt box for chat agents, 'agora agent prompt', live trusted-devices reload; fix stale agents and approvals after...
- #126 perf(hub,node): TCP_NODELAY and an event-driven terminal relay (echo 80 ms -> 2.6 ms p50); browser perf script and shared...
- #132 feat(node,web): git.log command and History view (ADR-0037)
- #133 feat(node,hub,web): chat transcript stream and conversation view (ADR-0038)
- #134 feat(mesh,node,hub): refs on messages between nodes (ADR-0035)
- #136 feat(adapters,node): ACP (L2) bridge
- #137 docs(adr): propose 0039, a shared board across nodes
- #138 feat: persist shared boards in SQLite and show them in the console (ADR-0039)
- #139 feat: cross-node #channels on shared projects (ADR-0039)
- #140 docs(adr): propose 0040, boards and leases in the client snapshot
- #141 feat: agora hub ssh install, a node installed and enrolled over SSH (ADR-0034 accepted)
- #147 docs(adr): propose 0041, signed grants for routed sensitive commands (T1)
- #150 feat(adapters): Codex mesh injection through -c overrides (P4-05, part)
- #151 fix(hub): install cleans up after a failed download; findings of a real SSH run
- #152 fix(node): resync numbering and re-announce when the hub is ahead of a returning node
- #163 docs(adr): propose 0042, usage from agent files (P4-05)
- #166 fix(node): read an agent's usage file one last time after it exits (ADR-0042)
- #171 fix(node): send a prompt's Enter as its own write after the text
- #175 claude/tui slice 1
- #176 feat(tui): answer a waiting approval from the keyboard with this terminal's own key (ADR-0043 slice 2)
- #177 feat(tui): open an agent's terminal through the hub from the console (ADR-0043 slice 3)
- #178 feat(tui): conversation view, stop and a usage line in the console (ADR-0043 slice 4)
- #180 feat(tui): the console header shows the hub's cost estimate
- #182 feat(cli): agora update replaces the program with a checked release (ADR-0019)
- #186 feat(node): refuse adapters from a revoked publisher (ADR-0044)
- #190 feat(platform): Windows named-pipe control channel (ADR-0045 W1)
- #191 feat(platform): ConPTY terminals on Windows (ADR-0045 W2)
- #192 feat(platform): Windows process view (ADR-0045 W3)
- #193 test: PTY-backed tests on Windows (ADR-0045 W4)
- #197 feat(hub): installable web page and a link in approval notices (ADR-0046)
- #200 feat(platform): confine a PTY process with Landlock (ADR-0047 S1)
- #201 feat(node): confine agents under the sandbox policy (ADR-0047 S2)
- #203 feat(node): confine adapter-hosted agents too (ADR-0047 S3)
- #204 feat(node): manifest sandbox requests, honoured for trusted kinds (ADR-0047 S4)
- #206 feat(platform): macOS confinement with Seatbelt profiles (ADR-0047)
- #207 feat(hub): team members with roles; a viewer cannot change anything (ADR-0049 T1a)
- #208 feat(hub): append-only audit trail and export (ADR-0049 T2a)
- #209 feat(hub): members see and work in only the projects granted to them (ADR-0049 T1b)
- #210 feat(web): the owner reads the audit trail in the app (ADR-0049 T2b)
- #211 feat(node): policy limits which projects a trusted device may sign for (ADR-0049 T1c)
- #214 feat(node): limited devices make every changing command need a grant (ADR-0049)
- #216 feat(desktop): a pinned-CA loopback tunnel for the desktop shell and agora hub fingerprint (ADR-0048 D1)
- #223 fix(hub): a passkey belongs to the person who added it, so a member cannot sign in as the owner
- #226 fix(node): resolve a project id before a name and refuse a shared name
- #229 feat(platform): Windows agent confinement (ADR-0050), switched off
- #236 feat(workspace): launch in selected folders and share project identity
- #238 fix(platform): let a Seatbelt-confined agent read the folders it was given
- #240 fix(node): confined Windows agent can commit (writable logs/refs, ADR-0050)
- #242 fix(desktop): check the hub against the pinned CA before remembering it
- #244 feat(node): a private temp folder for confined agents, and ~/ in sandbox policy paths
- #249 fix(platform): ACL recovery must not touch a running node's agents, nor block start
- #254 feat(node): refuse a confined launch in a root, the home folder, a secret folder or the node's own folder
- #259 fix(adapters): detection finds a phrase wrapped across rows (no wrong Idle on a narrow terminal)
- #260 fix(platform): let a confined macOS agent save a listed file through a sibling
- #263 fix(workspace): preserve selected folders and distinct machine identities
- #264 feat(node): a manifest added while the node runs is seen without a restart
- #266 fix(hub): a restarted node does not inherit its dead agents' claims on the shared board
- #268 feat(hub): the shared board stays in use while it holds unfinished work (ADR-0039 amendment A)
- #269 fix(node): Windows agents start in their folder, not C:\Windows (no \\?\ cwd)
- #271 fix(mesh): lease.held says when the holder's lease ends
- #283 test(hub): fix flaky ssh tunnel test on macOS
- #291 fix(hub): preserve shared boards for selected folders and running sessions
- #293 fix(mesh,node): a node hands over at most what the board takes and keeps the rest
- #298 fix(hub): restore persisted boards before join import
- #300 fix(node): the node's git runs no program an agent planted in the repository
- #306 fix(platform): Windows terminals report exit code 259 and take non-Unicode environment and folders
- #308 fix(platform): recovery finds a confined folder whose name is not valid Unicode
- #310 fix(node): pin the node's git to the Git folders recorded when it made the worktree
- #312 fix(platform): Windows named pipes survive an early client close and every path spelling
- #313 fix(node): innermost recorded worktree wins; test controls scrub git location vars
- #315 fix(platform): a second update on Windows works while the first one's old program still runs
- #316 fix(node): roll back unused branches after failed agent starts
- #318 fix(platform): private files and the adapter folder are owner-only on Windows too
- #321 fix(hub): identify the CA in signed TLS certificates
- #322 test(platform): bound the long-lived terminals in the concurrent spawn test (#317)
- #325 perf(node): read HEAD from the status the node already runs (6 → 4 git processes per check)
- #326 fix(node,platform): files.read checks where the opened file really is (link swap race)
- #329 perf(node): ref-only git commands skip the filter question (project open 6 → 3 processes)
- #331 fix(platform): Windows private files are owner-only from their creation on (#320)
- #333 fix(node,platform): files.list and the watcher list a folder through its checked handle
- #334 feat(node): report the running agents' memory in NodeResources (L9)
- #340 feat(vt): cells carry their style (colour and SGR attributes)
- #344 fix(node): the node's log says why it could not reach the hub
- #345 fix(node,platform): preserve the watcher budget through checked folder handles
- #346 feat(tui): editor-like console with the agent's live terminal in colour
- #347 feat(node): a terminal subscriber gets the screen in colour, then its size
- #352 perf(node): an agent start runs 12 git processes instead of 30, and Windows shows a folder once
- #356 test(node,platform): link-swap race tests use a junction on Windows instead of skipping
- #360 fix(node): stopped adapters end, failed resumes leave the mesh, old acks keep buffered events
- #361 fix(node): late approvals deny, secret-holding folders refused, diff stays in its folder
- #362 fix(vt,node,adapters): snapshots restore style and modes, a stuck adapter cannot freeze the node
- #363 fix(hub,mesh): replaced connections, their relays, lease rollback and renewal, answered asks
- #364 feat(protocol): directory.list and agent.forget (ADR-0053 accepted)
- #365 feat(hub,web): agent.forget, forget a closed agent for every client (ADR-0053)
- #368 feat(node,hub): directory.list, the node half of the folder picker (ADR-0053)
- #369 perf(node): a launch answers without its own git status; the watcher, woken, counts the folder
- #374 perf(node): the git-process cuts #352 lost (refs_only, one probe per status, inspect asks only the branch)
- #376 perf(node): an uplink batch reads only its own events from the buffer
- #377 fix(node): a folder listing answers its first 500 by name, not the first 500 it reads
- #378 feat(tui,hub): pick a folder on a machine and start an agent there; the hub agrees on directory.list
- #381 feat(node,hub): a node that lost unacknowledged events resynchronizes (ADR-0054)
- #382 test(agora,node): a capability a node offers is one the real hub agrees on
- #387 feat(node): a resync keeps a running agent's board work (ADR-0055)
- #391 fix(hub): a command whose client left still gets its outcome in the audit trail (L17)
- #397 feat(hub): the audit trail names the session that did each row (L16)
- #399 feat(mesh): the MCP instructions tell an agent what the mesh offers
- #402 feat(protocol): ADR-0057 schema for agents that start agents (stage 1/3)
- #409 feat(web,tui): helpers under their parent and the agent.start approval card (ADR-0057, stage 3/3)
- #410 feat: adapter notices, modes and models — protocol, bridge, node, hub (ADR-0058 stage 1)
- #411 feat(web,tui): show adapter notices, choose an agent's mode and model (ADR-0058 stage 2)
- #414 fix(node): adapters get the right temp folder; an unchanged terminal size is not applied again
- #419 fix(tui): conversation lines fit the width, and the mode/model line follows a switch
- #420 fix(node): link after enrolling a node that ran as local; hub says why it refuses
- #422 feat(node): ACP and adapter agents get the mesh
- #426 fix(adapters): a stderr tail keeps the lines that name an error among routine ones
- #431 fix(tui): the split view shows an agent.start request whole and helpers under their parent (ADR-0057)
- #434 feat(protocol): launch options in the schema and the manifest format (ADR-0059, stage 1)
- #435 feat(protocol,node): session ledger and schema for Resume (ADR-0060 stage 1)
- #436 feat(node): launch options, skip_permissions policy and signed choices (ADR-0059, stage 2)
- #438 feat(web,tui): launch options in the start window, "Don't ask" confirmation and badge (ADR-0059, stage 3)
- #439 feat(web,tui): Resume and Start again for interrupted agents (ADR-0060 stage 3)
- #450 fix(hub,web): a browser stays signed in for 30 days, extended on use
- #453 fix(link): notice silent hub/node/window links, come back sooner, name failed mesh messages
- #458 feat(mesh): agents know who else is here (workspace_status, richer agents_list, presence notices)
- #459 feat(hub,web): screen password, lock and idle lock (ADR-0067 rung 1)
- #460 feat(node): shipped agent manifests built in; say why an agent is not installed; trust hint off PATH
- #461 feat(agora): plain `agora` brings this machine up and opens it (ADR-0062 rung 1)
- #463 chore: version 0.3.8 (integrates #458 #459 #460 #461 #462 #453)
- #467 feat(hub): the hub owns whether a machine is online (ADR-0070)
- #469 fix(agora): plain agora opens the browser by default on a desktop
- #476 fix(protocol): dial loopback names over IPv4 first, IPv6 as the fallback
- #479 fix(node,web): say device and policy changes in words, not log lines
- #480 fix(node,web): reach a restarted hub within 1.5 s
- #484 feat(web): a phone-sized window and a terminal key bar (ADR-0067 rung 2)
- #499 feat(tui): o browses the selected agent's files, as the web's file browser (ADR-0063)
- #513 feat(hub): a terminal watched from several windows takes the smallest size
- #520 fix(node): count changed files only inside a workspace folder
- #521 fix(node): name every file of a folder workspace's diff from the folder
- #524 fix(mesh): agents_list lists the project's agents on every connected machine
- #525 feat(vt): read the scrollback (history_len, history_cell, history_line)
- #538 feat(tui): the wheel scrolls an agent's tab back through what it showed (TUI review)
- #539 fix(tui): conhost gets 16 colours (its 256-colour grey came out orange)
- #544 test(node): the device trust replay test waits for the clock instead of a fixed 5 ms
- #552 fix(tui): a selection in a scrolled-back tab highlights and copies the lines shown
- #553 feat(node): the first run asks once whether to start Agora at login (ADR-0062 item 6)
- #558 test(agora): restore and revocation drills; fix(hub): a machine revoked while connected is shown offline (R8)
- #560 fix(node): the lock guard is private, never a link, and waited for at most 10 s (review of #551)
- #562 feat(hub): the hub's own numbers at /api/metrics, opt-in and owner only (architecture review R8)
- #564 fix(node): under a service the supervisor exits 0 for every end it decides itself (decision on #563)
- #566 fix(node): agora down fails visibly on a held guard; lock refusals are named; aligned token buffers (follow-ups to #560)
- #567 fix(node): the front door's own logs are opened and rotated as the supervisor's are (#556)
- #569 fix: five proof-driven bug-hunt fixes (mesh addressing, manifest validation, TUI picker, flaky test)
- #578 fix(platform): LaunchAgent follow-up to #563 (review findings 1–7, Login Items measured)
- #579 fix(platform): agora service on Windows leaves a task of its name that Agora did not write alone
- #584 fix(platform): #578 follow-ups: Login Items checked first, one error line, exclusive renames, no first-run offer without a...
- #589 test: harden five timing tests against CI runner stalls, and fail a hang fast
- #603 feat(agora): on macOS, agora update says the Local Network permission may be asked again
- #658 feat(hub): at most 1024 commands wait for one node; one more is refused before it is sent (R5)
- #694 chore(deps): update prost, sha2, toml, rusqlite, pixelmatch, vite and plugin-react; group Dependabot updates
- #710 feat(hub,cli): the hub names its LAN addresses in its certificate, and agora join finds hubs open for pairing (ADR-0065 st...
- #732 fix(cli): the front door follows a running hub's own port, and down refuses a linked run folder first (F961, F962)
- #733 fix(node): a hub at an IPv6 address is dialled; device listing and enrollment give up on a silent hub (F970, F971)
- #735 fix(node): an agent's folder swapped for a link is not read through (F1011)
- #754 fix(tui,platform): a web address with a query string (&) can be opened
- #755 fix(tui,platform): a percent-encoded web address can be opened
- #758 fix(node): an agent never spoken to is started again when resume finds nothing
- #761 feat(node): agents start through the terminal holder and survive the node (ADR-0079 W2 step 2)
- #768 feat(protocol): the preview messages, codes and capability (ADR-0088, schema only)
- #771 feat(protocol): a structured agent's conversation, schema only (ADR-0090 step 2)
- #774 fix(platform): the node's systemd unit keeps the holder and agents on stop (KillMode=process)
- #776 fix(node): the holder reads the terminal of an ending agent nobody reads (macOS lost-start)
- #780 feat(hub): machine and hub certificates renew themselves, schema and hub side (ADR-0085)
- #781 feat(hub): keep the last session config and slash commands per agent and send them after a snapshot (ADR-0090 step 5)
- #787 feat(protocol,hub,node): plan limits of subscription agents, schema and Codex reader (ADR-0091 steps 1-2)
- #805 fix(web,node): split tabs, group-by row, first terminal paint, reattached state
- #814 fix(hold,platform): an ended pipe agent's input is closed and what it left in its session ends with it (F1300, F1301)
- #815 fix(node): a skip-permissions card is withdrawn by either switch of the same setting and never raised for a stopped agent...
- #817 fix(node): an idempotent retry that overlaps its first attempt waits for its answer instead of running again (F1360, F1361)
- #819 fix(cli): agora join never prints a peer's refusal raw nor lets it choose the sentence (F1400)
- #825 feat(node): doctor and status say when the agent keeper is older
- #831 test(cli): retry the closed-output case when a start fails with text file busy
- #840 perf(hub): group board members in one pass
- #842 perf(hub): move node event persistence off Tokio workers
- #844 perf(hub): reload proxy trust off Tokio workers
- #851 perf(vt): append SGR sequences to a repaint buffer
- #852 perf(node): format terminal repaints outside the screen lock
- #856 fix(desktop-tunnel): bound connections and cancel them on drop
- #857 fix(platform): on Windows, a bare command installed as a .cmd shim (npx) is found and starts
- #859 feat(mesh): claim a task for a chosen agent and build the data-wrapped prompt (ADR-0095 step 2, broker part)
- #863 fix(node): session discovery probes off the supervision thread, re-verified identity (#828)
- #864 fix(platform): holder link read-timeout case and exact send deadline in LocalStream (#830)
- #865 fix(node): write worktree files through verified folder handles
- #876 feat(node): start and report agents installed by agora agent install (ADR-0087 items 3, 6)
- #952 fix(cli): discover the latest release on Windows
- #961 fix(node): a held agent's first restart after a crash starts a new holder instead of failing (#951)
- #975 test(node): the post time-out test waits for the conversation, not a fixed 200 ms
- #979 fix(platform): a Windows pipe client keeps waiting for a free instance when several connect at once (#974)
- #982 fix(node): the holder refuses an agent id longer than 256 bytes so every reply that names an agent fits a frame (#929)
- #985 fix(node): a repository with no commit yet shows its files as new instead of internal (#941)
- #986 fix(hub,cli): hub writes wait for other processes; front door tests read status rows, not substrings (#935)
- #995 fix(hub): a node link whose opening cannot be recorded is ended, never kept while shown offline (#957)
- #1001 fix(node): a link to itself or a ring of links answers files.outside_root, not internal (#924)
- #1005 test(node,tui): tests that start sh skip without it, and the history test accepts a newer ConPTY's line endings (#972, #973)
- #1010 fix(node): a confined agent may read and run the mesh bridge, the node's own executable (#896)
- #1024 fix(node,platform): an adapter or ACP agent that cannot be confined here is refused before its worktree exists (#897)
- #1032 fix(node): mode, config and model switches check confined_only by the agent's own launch (#1009)
- #1034 fix(cli): agora password set/clear change the password, sessions and passkeys in one transaction (#1029)
- #1047 fix(web,tui): a refused start for a member or viewer says their role, not a device limit (#1044)
- #1055 fix(node): an approved mode refused by the policy names the mode id; doc comments on their own items (#1033)
- #1078 fix(adapters): list-state.json is locked, read and replaced through one held agents folder (#1000)
- #1079 fix(node): a holder keeps at most as many agents as one List reply can name (#983)
- #1083 fix(node): unregister closed chat subscriptions
- #1085 fix(platform,node): the holder link's send deadline holds whatever the write timeout, and EINVAL means a closed peer only...
- #1088 feat(hub): a member browses, chooses and starts in folders of a project granted on that machine (#1049)
- #1092 fix(node): a kept adapter's newest options, config and commands come from the holder's replay on take-up (#1080)
- #1095 feat(protocol,hub,web): a window gets recent Team chat history (ADR-0103)
- #1100 feat(protocol,node,hub,web,tui): a kept agent keeps its usage counters across a node restart (ADR-0104 steps 2-3)
- #1102 fix(node): an agent that joins the mesh again waits for its endpoint's lock to be let go (#1093)
- #1118 fix(node): on Linux a confined start is refused when a grant reaches the node's data, manifests or socket folder (#1114)
- #1139 feat(protocol,hub): a window is told the role of the person it signed in as (ADR-0106 steps 1-2)
- #1155 feat(protocol): define durable task handoff wire messages (ADR-0109 step 1)
- #1161 fix(adapters): a wrapped phrase still requires the whitespace a manifest puts at its ends (#708)
- #1164 fix(node): a helper's prompt is checked for the footer text the way the screen rules read it (ADR-0057)
- #1165 fix(platform,node): Linux checks each grant again on what it opens for Landlock (#1150)
- #1167 fix(platform,adapters): two installs at once on Windows no longer fail opening the install lock
- #1168 fix(node): a pairing peer that never answers the WebSocket upgrade ends the pairing in time (F1440, #1150)
- #1169 test(cli): the decision-at-stop test waits for the decision's line to be written, not 300 ms (#1150)
- #1171 fix(node): a terminal's end is seen while its output flows, and a late subscriber gets the exit code (F1480, F1481, #1150)
- #1174 fix(node,tui,cli): join, sign-in and panel end when their wait runs out, not when a slow name lookup does (#1150)
- #1176 fix(node): a terminal subscriber that fell behind a crashed process is never repainted with the restarted one (F1500, #1150)
- #1179 feat(adapters): every [[typed]] rule must need a regex, so a footer word broken mid-word cannot pass (#1150)
- #1180 fix(platform): a Windows pipe operation cut short by its timeout keeps any count the system reports (#1150 G1)
- #1182 test(node): the F1500 lag test runs on Unix only (main is red on Windows)
- #1191 test: three flaky tests made deterministic (fork-window copies, one-shot timing) (#1150)
- #1196 fix(core): refuse branch names git refuses; manifest spec says adapters restart
- #1198 fix(node): say when an agent reported its own state
- #1200 fix(i18n): keep spaces in Fluent literals and arguments; trim at parse like Fluent
- #1217 fix(node): verify a worktree's git links before reading or removing it (T8b)
- #1222 feat(tui): the terminal client reads theme files (ADR-0113 step 3)
- #1228 feat(web,tui): theme packs: themes, layouts and keys in one file (ADR-0113 step 2)
- #1235 fix(cli): a closed output pipe never makes an agora command crash (#1150)
- #1239 fix: evidence audit F182x of the fleet view, project id fold and plugin sandbox
- #1240 docs: architecture gap review, roadmap update, no competing product named (2026-11-26)
- #1247 feat(cli): agora manual, how to drive and customize Agora, written for coding agents (M6.5, G10)
- #1252 Batch 1: plugin author kit (M5.7) and visual pass (M1.4)
- #1253 Batch 2: the terminal client remembers the start choice (M2.2); the repaint restores scroll region and origin mode (M7.10)
- #1254 Batch 3: visual-pass follow-ups; macOS holder-test flakes fixed and made diagnosable
- #1257 fix(node,hub,adapters): audit round 15: lost queued prompt, second node on a folder in use, hub accept loop, oversized fo...
- #1258 Claude/windows m26 stop

The others (452), by number:

1, 2, 3, 4, 5, 7, 8, 11, 12, 13, 15, 19, 22, 26, 30, 31, 34, 37, 38, 39, 40, 44, 45, 46, 50, 51, 52, 54, 56, 57, 60, 62, 64, 66, 67,
73, 74, 75, 82, 83, 84, 90, 91, 92, 94, 95, 97, 98, 101, 102, 107, 111, 112, 113, 115, 116, 117, 120, 121, 122, 125, 127, 128, 129,
130, 131, 135, 142, 143, 153, 154, 155, 156, 157, 158, 159, 160, 161, 162, 164, 165, 167, 168, 169, 170, 172, 173, 174, 179, 181,
183, 184, 185, 187, 188, 189, 194, 195, 196, 198, 199, 202, 205, 212, 213, 215, 217, 218, 219, 220, 221, 222, 224, 227, 231, 232,
233, 234, 239, 243, 245, 246, 248, 251, 255, 256, 258, 261, 262, 265, 267, 272, 274, 275, 276, 277, 278, 280, 285, 287, 288, 292,
294, 295, 301, 302, 304, 305, 309, 311, 323, 324, 328, 332, 335, 336, 337, 338, 339, 341, 342, 348, 349, 350, 351, 353, 354, 355,
357, 359, 367, 370, 372, 373, 379, 380, 383, 385, 386, 388, 389, 390, 392, 393, 394, 396, 400, 401, 404, 406, 412, 413, 415, 416,
417, 418, 421, 423, 424, 425, 427, 428, 429, 430, 433, 442, 443, 447, 449, 455, 456, 457, 462, 465, 466, 471, 481, 485, 490, 492,
500, 501, 502, 504, 505, 507, 508, 510, 511, 515, 516, 518, 522, 526, 527, 528, 529, 532, 533, 534, 536, 537, 540, 541, 542, 561,
568, 570, 572, 575, 576, 577, 580, 583, 585, 586, 588, 590, 595, 597, 601, 604, 608, 613, 614, 615, 616, 648, 651, 654, 659, 660,
661, 662, 669, 670, 671, 675, 676, 677, 678, 698, 701, 704, 706, 707, 709, 711, 719, 723, 727, 731, 737, 738, 747, 749, 751, 753,
756, 757, 759, 762, 763, 764, 765, 766, 767, 769, 770, 772, 773, 775, 777, 778, 782, 784, 785, 786, 797, 798, 799, 801, 802, 804,
807, 808, 812, 816, 818, 820, 821, 822, 823, 824, 826, 827, 832, 833, 836, 838, 846, 849, 854, 858, 860, 861, 862, 866, 867, 868,
869, 870, 872, 878, 880, 884, 886, 888, 890, 891, 892, 899, 911, 916, 948, 963, 971, 977, 980, 987, 988, 994, 1002, 1003, 1013,
1022, 1025, 1037, 1038, 1039, 1041, 1043, 1046, 1051, 1053, 1056, 1057, 1058, 1059, 1061, 1062, 1063, 1064, 1065, 1066, 1067, 1068,
1071, 1072, 1074, 1075, 1076, 1081, 1084, 1087, 1090, 1097, 1098, 1109, 1110, 1112, 1130, 1131, 1135, 1153, 1162, 1163, 1170, 1172,
1173, 1178, 1183, 1184, 1185, 1186, 1188, 1189, 1192, 1193, 1195, 1201, 1202, 1207, 1211, 1215, 1220, 1224, 1227, 1229, 1230, 1232,
1236, 1238, 1241, 1245, 1246, 1248, 1249, 1250, 1251, 1255, 1256
