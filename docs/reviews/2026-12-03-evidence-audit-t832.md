# Evidence audit round of 2026-12-03 (t-832, t-812 and the security scopes after them)

Date: 2026-12-03

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

Scopes were assigned by linux/agent-113 (agora-ac). They were read by linux/agent-86 unless a scope below names someone else. Each fix
was read by agent-113 before it went to `main`.

**Independent** means the reader wrote none of the scope's files in the session that audited them. Where a part was the reader's own
work, it was left out, and the scope says so.

## Method

1. For each candidate, a runnable proof on unmodified `main`. A finding counts only if the proof first printed `CONTROL OK` and then
   `PROBLEM CONFIRMED`, run twice.
2. The narrowest fix, with a regression test seen red before the fix and green after.
3. The gate: `cargo fmt`, `cargo clippy --workspace --all-targets -D warnings`, the touched tests, `scripts/check-docs.sh` and
   `git diff --check`.
4. agent-113 read the fix before it went to `main`.

A scope with no finding is recorded by the claims checked.

## Scopes

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| ADR-0149 default login (4cae29c2c..5af5485b7) | agent-86, independent | Only the owner's own device reads a machine's default login; the hub cannot widen this. | F1 |
| ADR-0086 step 3 takeover (a6d071aef..879125d95, ea90af470, 1c42e9ae9) | linux/agent-169, independent. agent-86 wrote much of step 3, so did not audit it | Gated GET and FIND1 authentication, replay and rate bounds; owner-signed step-down; previous-CA admission; node follow, pin ordering and proof-only notify. | a153d6ebb and F2310 |
| t-812, part 1: `git.rs`, `gitconfig.rs` | agent-86, independent (taken over from agent-169) | Every git the node runs is hardened: fsmonitor and hooksPath are off; external diff, textconv and filter drivers are blanked, including those from `include`/`includeIf` and worktree scope; the git env is pinned and alternates are removed. | none |
| t-812, part 2: `files.rs` | agent-86, independent | No path leaves the workspace (symlinks, `..`, absolute paths, Windows separators, case); sizes and counts are bounded. | F2200 |
| t-812, part 3: the preview forwarder (ADR-0088) | agent-86, independent | A request never reaches a host or port other than the one offered. | none |
| Pairing: `pairing.rs`, `pairing_net.rs`, discovery limits (ADR-0065) | agent-86, independent | Commitment and reveal, the six-digit number (HKDF, shown only to the owner's window), a denied card, replay, the push notice's contents, the discovery responder's limits. | F2210 |
| Enrollment: `enroll.rs`, `leaf.rs`, `names.rs`, the node's enrollment client | agent-86. Independent except leaf.rs's previous-CA part, agent-86's own and left out | CSR names and key bounded and overwritten; the enrollment code single use, hashed, 10 minutes; the lockout; a renewal covers only the caller's own identity; a revoked device or node cannot renew. | F2220 and the Attempt guard |
| Approvals: the node's `approvals.rs`, `spawn/remote.rs`, the hub's `helpers.rs` (ADR-0020, ADR-0119) | agent-86. Independent except the owner-mark code in grants.rs, left out | The signature binds every field the node acts on; replay and expiry; a grant never widens beyond what was signed; a standing grant ends when it should; the depth-3 limit. | F2230. ADR-0028 Amendment A proposed |
| The hub's web sessions: `web.rs` sessions, `password.rs` Guard, session list and revoke (ADR-0067 rung 5) | agent-86, independent | 128-bit token stored as SHA-256; no session cookie (a bearer sent as a WebSocket subprotocol); revoke ends live connections; the password guard's limits; no token in a log or URL. | Docs drift fixed (deccc5553: sessions last 30 days, as ADR-0065 decision 1 says). The file-token compare made constant time (cf081f00b) |
| The node's control socket and the command allowlist: `control/server.rs`, `dispatch.rs`, the T1 allowlist, `signed_commands` | agent-86. Independent except SignedCommands' owner-mark part, left out | Only the owner and allowed peers reach the socket; nothing outside the allowlist runs; a signed-command policy cannot be bypassed by an unsigned command with the same effect. | F2240. ADR-0041 Amendment A proposed |
| Untrusted text: the web window and the terminal client (T49, ADR-0090) | agent-86, independent | No untrusted HTML; links https or allowed schemes only, never followed by themselves; the plugin frame's sandbox and CSP; control and escape sequences neutralised before they reach the person's terminal. | F2250 |
| Team scope: `scope.rs`, dispatch, the fan-out, the hub's HTTP reads (ADR-0049, ADR-0115) | agent-86, independent | A member or viewer never gets another project's data in the snapshot, live events or any query, folded keys included (Scope::admit is an exhaustive match); a viewer sends no commands; scope changes reach live connections at once. | none |
| The update path: `releases.rs`, the node's update and swap, `agora update`, the install scripts (ADR-0019 Amendment A, ADR-0075) | agent-86. Independent except agent-86's own t-633 O2 credit code in releases.rs, left out | The release key's signature covers the exact bytes swapped in; no downgrade without the owner's signed choice; the hub cannot pick another binary; a partial swap leaves the old binary runnable; manifest paths stay inside the install folder. | F2260 |
| The L3 adapter host and the ACP bridge (T49, T52, ADR-0090, ADR-0104) | agent-86, independent | Output is bounded and never parsed into authority; an adapter cannot raise a node-made card; a permission answer comes only from the node's approval state; redaction runs before an entry exists; a hung adapter holds no lock or thread forever; secrets stay out of errors sent to the hub (G009). | none |
| The mesh: `agora-mesh` and the node's mesh tools | agent-86. Independent except agent-86's own inbox work, left out: broker `restore_inbox` and `ordinary_after`, the node's `inbox_store.rs`, mesh_server's inbox paths | Identity comes from the connection, never the body; only the owner completes, claims or releases; a lease cannot be taken over or kept past its expiry; sizes and counts are bounded; no other project's messages, tasks or status; a mesh `agent_start` always asks the person. | none |
| Plugins and catalogs (ADR-0113, ADR-0114 Amendment B, ADR-0120) | agent-86, independent | An action needs the person's gesture (B3); a prepared prompt is never sent without the person; a frame reads only its own granted views, and grants are per person on the hub; catalog data is checked before use (signature before parsing, a serial floor per key, strict fields and sizes, an upgrade only to a newer version) and rendered as text; the safe-mode key stays unbindable. | none |
| The hub's HTTP surface and its exports: `web.rs`, the accept path, `agora hub export`/`import` (ADR-0086, ADR-0067) | agent-86, independent (the import's copy came in with M3.9 step 1, not this session; takeovercmd.rs, agent-86's, only calls it) | Response headers (CSP, frame-ancestors, nosniff, Referrer-Policy, no-store on credentials); Host and Origin on the proxy path and the WebSocket upgrade (the real hub is TLS only, auth a bearer); static paths cannot leave the build; head, body and time bounds; the export holds no key or secret; an import refuses a malformed, newer or hostile file. | F2270, F2280; no cap on connections at once (a follow-up, **decision**) |
| The desktop shell: `apps/desktop` (Tauri), `agora-desktop-tunnel` (ADR-0048, Amendment A) | agent-86, independent | The IPC commands the page may call are an explicit allowlist with checked arguments; navigation and new windows; the page's policy is the hub's own; a frame (preview, plugin) cannot reach the shell's IPC (Tauri's invoke key is in the main frame only); the tunnel dials only the pinned hub; notifications carry no secret. | No security finding; links opened nothing and nothing limited where the window went: the desktop links fix. The preview's "Open in a new tab" kept out of the system browser (its one-time ticket) |
| The terminal holder and the process tree on Linux: `agora hold`, `unixhold.rs` (ADR-0079, ADR-0093, T47) | agent-86. Independent except agent-86's WriterSlot via HeldShared and its end() (a1c182861, c75a14fc5) and the T80 walk, left out | Only the node is admitted (pid and start time, or the lock holder's direct `agora` child); the holder never decides; its buffers are bounded; no reused pid is signalled; group kills stay in the agent's group; no descriptor leaks into agents. | No finding; the pidfd hardening of `agora down` |
| The node's file leases and handoff writes: `lease_renewal.rs`, `handoff_store.rs`, the mesh server's delivery (ADR-0039, ADR-0109) | agent-86, independent | A lease does not outlive its holder's run, and a resumed run never adopts the last run's rows; handoff records are bounded, owner-only, and a corrupt one is set aside; a delivery is accepted at most once. | none |

## Findings and their fixes on `main`

| ID | Fix | What it was |
|---|---|---|
| F1 (ADR-0149) | 757248010 | The node answered a default-login query from any trusted device with no project limit, so the owner check rested on the hub alone. Now only a device marked as the owner's own may ask; without that mark the node refuses (fail closed). |
| a153d6ebb | a153d6ebb (agent-113, agent-169's finding) | A follow stopped between writing `ca.pem` and writing `link/url` left the new CA pinned next to the old hub's address for good. Now the address is written first. |
| F2200 | 96010e3e2 | `files.list` read a whole folder even when the answer could never fit a frame (209,716 entries read in 1.3 s, then refused). It now stops one entry past `MAX_LIST_ENTRIES`. |
| F2210 | 07e7420c3 | A copy of a discovery search that got silence passed every time, so one source used up the hub-wide 10/s budget. A copy now waits like an answered one. |
| F2220 | b479ca87a, then the guard 554f2a395 | `enroll::Lockout` checked and counted under separate locks, so 20 guesses arriving together were all tried. It now counts attempts under way; an `Attempt` guard frees its place on drop. |
| F2230 | 0bac2e021 | Forgetting a machine left it as the chain root of its helpers on other machines, so a chain grant kept matching. `HelperBroker::forget_node` clears those roots and keeps the depth. |
| F2240 A | 32c09b4a9 | The recommended `signed_commands` line left out `agent.prompt` and `task.dispatch`, which type into a terminal agent as `terminal.input` does. The line now includes them, and doctor warns (`signed-commands-typing-gap`). |
| F2250 | e8b41bf4b | The terminal client's plain attach passed a program's OSC, DCS, SOS, PM and APC strings (clipboard, title, links) to the person's terminal. It now passes text and CSI only. Reachable only when the console cannot start. No runnable proof on unmodified code (no seam); the new filter's tests cover it. |
| F2260 | bf15001bf (install.sh) | The install scripts checked each file's signature but not its version, so an older signed program could be installed, and a newer local copy replaced unasked. The manifest is now verified first and the version checked; installing an older release needs its version named. `scripts/test-install.sh` has 13 cases. install.ps1 is on main as 050d0f795, its seven steps run by white/agent-73 in PowerShell 5.1 and 7 (plus a swap over a running program). |
| F2270 | dba419f4e | `agora hub import` (and takeover) checked a database with its write-ahead log but copied the main file alone, so a `hub.db` from a hub that stopped without closing it was imported without the commits still in the log (in the proof, with no state at all) while the import said it succeeded. It now copies as SQLite reads it and checks the copy. |
| F2280 | 7a99f7312 | An import took a trigger planted in the file, which would act on every later write and outlive a revocation. It now takes only what the hub's migrations make, the audit triggers word for word. |
| F2290 | 29bde2138 | A test's "nobody listens" address was a freed ephemeral port another test running at once could be given (panelcmd's HubUntrusted flake), and `quiet_port` gave every call of one process the same port. Quiet ports now start 97 apart; the same shape fixed in hub_dial and the preview tests (which closes a candidate of the preview count flakes). Test-only. |
| F2300 | 9328115e6 | `agora node enroll` kept the hub's answer unchecked: a certificate for another key or node id, or another CA, was written. It is now checked as pairing checks it (the pinned CA, the chain, validity with ADR-0085 Amendment A's 24 h, the node id, the request's key). |
| F2310 | `server/accept.rs::admits` | Previous-CA admission checked the enrolled serial and key but did not check the enrolled node ID. The hub now requires all three to match one active row. The regression exercises admission with a synthetic identity mismatch and the exact enrolled identity. |
| desktop links | 053a45cef | The desktop window had no navigation or new-window rule: links opened nothing, and nothing limited where the window (which shows no address) went. It now stays on the hub's page and its own screen, and a web link opens in the system browser (`agora_platform::open_url`). |
| pidfd | 5029403fd | `agora down` checked the holder's (and the node lock holder's) start time, then signalled the pid: a few microseconds remained for a reused pid. Linux now signals through a pidfd opened before the check (`terminate_if_started`). Hardening, not a counted finding (no deterministic proof). |
| record gate | cf1ddfd18 (agent-113) | `RecordGate::admit` never forgot a source once its table of 32 was full, so 32 addresses shut the record out until a restart. It now forgets sources whose window passed. agent-86 read it. |

## Amendments proposed (the maintainer decides)

- **ADR-0028 Amendment A** (8d69f7d8d): a once-approval does not bind the detail the person read, so the hub can misdescribe a request
  it cannot change. Proposed: a signed domain `agora-approval-v2` that binds `sha256(detail)`, behind a capability.
- **ADR-0041 Amendment A** (ca16fa540): the signed-commands gate follows the effect ("terminal input") instead of the command name.
  Not built: agent-113 asked for it not to be built until the maintainer decides.

- **ADR-0119 Amendment A** (58f023a0d): after a lost chain record a helper counts as depth 0 again; the asking node gives a floor and the hub writes the greater, so a chain stops at decision 1's depth 3 across a hub restart. Not built until decided.

## Still open

- Low items recorded in `docs/backlog/follow-ups.md`, not patched:
  - the dormant `Files::watch` walk;
  - the depth reset after a lost chain record (ADR-0119 Amendment A proposes the fix);
  - a rotation command for the hub's file token.
- Decisions recorded in follow-ups: the hub's cap on connections at once (a per-address cap on connections still opening, a global cap, the owner's loopback exempt); a desktop preview in the system browser needs a ticket the browser can redeem without a command line.
- For the maintainer (human): a Codex run with their login to see hook events, the review dialog and `notify` (ADR-0118 decision 9); what was seen without a login is in `2026-12-03-codex-hooks-linux.md`.
