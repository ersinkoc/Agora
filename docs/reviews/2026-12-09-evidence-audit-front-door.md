# Evidence audit of the hub front door (t-5169)

2026-12-09, blackview, Linux. Baseline `f8c4d2e5c`.

## Finding F516901

**The removed-browser message overstates what hub removal does.** Settings could show “Trusted on 1 machine” and tell the same
browser that its old key could never be approved and its requests would be refused. The hub keeps the removal in its device
directory. A machine can still honor the owner's explicit local trust decision, as described in
[ADR-0081](../adr/0081-a-replayed-revocation-does-not-undo-the-owners-re-trust.md) and observed in
[RM-36](real-machine-checklist.md#rm-36-a-replayed-revocation-does-not-undo-the-owners-re-trust).

The Settings regression renders a removed browser with one machine reporting trust. It first checks the trust count, then checks
that the help text describes both decisions. Against the baseline it failed twice on the first wording assertion, with the old
blanket refusal in the rendered card. The correction updates English and Turkish and explains when to reload other tabs after
starting again with a new key. The same regression passed three consecutive targeted runs after the correction. The Settings redesign suite and both
browser themes exercise the actual card.

## Review coverage

| Area | Evidence |
| --- | --- |
| Machine pairing and certificate names | Compared the CLI and node pairing paths and the hub state and TLS paths with [the pairing spec](../specs/pairing.md). The numeric comparison belongs to the pairing exchange. The owner's window receives the comparison card. The node verifies the issued hub leaf against the approved CA and the dialed name before installing credentials. |
| Browser sign-in and sessions | Reviewed the hub's sign-in and connection acceptance code and the web sign-in client against [ADR-0049](../adr/0049-team-mode-users-roles-and-audit-first.md). Successful code exchange spends the code and stores the session hash in the same transaction. The hub checks access again on an open subscription. Browser unit tests cover fragment handling, sign-in results, and ending a session. |
| Browser, desktop and terminal client trust | Reviewed the device directory, node trust table and Settings states against ADR-0081 and the [threat model](../security/threat-model.md). Browser and desktop use the web device path. The terminal client keeps its own key and reads owner pairing notices. The web pairing tests check owner-only card visibility and clearing the card on a new connection. |
| Secrets | Reviewed pairing diagnostics, desktop connection log sanitization and browser fragment handling. The browser pairing UI tests check that it writes pairing state to neither storage nor the console. This was a targeted source and test review of the normal paths. |

The browser approval exchange described in section 6 of the pairing spec is a separate design. The node’s `Resume`
message carries the event continuation point after the connection authenticates. Browser session termination and device key removal
have distinct paths, as exercised by the session-locking and manual re-trust tests. This round reviewed the implemented
one-time code and passkey entry points and the client-side device trust presentation. Live guessing, copied-token replay,
and cross-restart and failover session behavior remain unverified here. The board tracks the live cases separately under t-5187.

## Checks

- Web test suite: 4,161 tests passed across 445 files. The focused Settings, sign-in, approval and pairing suites passed 61 tests.
- Web typecheck and production build completed. The build emitted a bundle-size warning.
- Chromium Settings screenshots checked in light and dark themes using the existing removed-browser demo.
- Twelve existing hub tests passed for pairing expiry, owner-only controls, the address rate limit, diagnostic redaction,
  single-use sign-in and expiry bounds, session ending and ownership, and device signing vectors. The test binary came from the team's Linux build export.
  The pairing, sign-in, device directory and TLS source files in that export matched the audit baseline byte for byte.
- Existing integration tests paired a machine and reconnected using its certificate, including a default hub reached by its LAN
  address. The node's existing test for the owner's local re-trust also passed. These used the Linux build export with the relevant
  pairing and trust source files checked against the baseline.
- `cargo fmt --all -- --check`, `scripts/check-docs.sh` and `git diff --check` passed.
- After main advanced to `ef9fb0d1a`, a clean export with the same patch passed 4,158 web tests across 445 files, typecheck,
  and the production build. The build again reported the chunk-size warning.

## Defensive acceptance checks

The commands below name existing Linux test executables from the team’s build export. The relevant source files and test fixtures
were compared with the audit baseline before the checks.

| Contract | Command | Result |
| --- | --- | --- |
| Sign-in code consumption, expiry and rate enforcement | `agora_hub-… a_code_is_exchanged_once_for_a_session_that_expires`, `agora_hub-… expired_codes_and_guessing_are_refused_alike_and_locked_out`, `agora_hub-… guessing_from_one_address_locks_it_out_but_not_the_owner_at_the_machine` | Passed. The tests exercise one-time exchange and the configured guards with local fixture inputs. |
| Session ending and device trust | `agora_hub-… locking_ends_the_session_and_leaves_machines_alone`, `agora_hub-… each_person_lists_and_ends_only_their_own_sessions`, `agora_node-… a_revocation_sent_again_never_undoes_a_newer_trust` | Passed. Session ending and a machine’s explicit device trust decision are checked independently. |
| Owner-only machine pairing | `pair_hub-… only_the_owner_may_open_close_approve_or_deny_and_only_the_owner_sees_cards` | Passed. Test member and viewer requests are refused and neither role sees the card. Approval signing was reviewed in source. |
| Machine pairing diagnostics | `pair_hub-… a_machine_is_paired_end_to_end_and_can_then_connect_with_its_certificate`, `pair_cli-… the_owner_opens_a_machine_joins_the_numbers_match_and_the_node_connects` | Passed. The disposable hub’s audit rows and the paired machine’s files and logs exclude the comparison number. |
| Session storage and browser fragments | `agora_hub-… sign_out_everywhere_ends_all_sessions_and_only_hashes_are_stored`, `npm test -- --maxWorkers=2 src/components/settingsRedesign.test.tsx src/net/session.test.ts src/net/approval.test.ts src/net/pairing.test.ts` | Passed. The hub stores session hashes and the client tests cover removing the sign-in fragment and keeping pairing state out of storage and the console. |

In a disposable Chromium stack, a fresh sign-in link completed and the new session appeared in browser storage. The test read
Chromium’s navigable history, request URLs, and captured hub and node stdout and stderr. It found neither test credential in
those surfaces. The runner was `node scripts/evidence-front-door-signin.mjs` in the audit export, using the repository’s browser
harness with local diagnostic capture. External proxy logs and other browser engines were outside this check.

## Part 2: live proofs against a disposable hub (t-5187)

Four live checks that Part 1 left to static review and unit tests. Each ran against one disposable hub (`agora hub run --listen
127.0.0.1:0` with its own `AGORA_HOME` and hub folder, never the machine's real hub), built from main `12241499e` in an export with
its own target. All devices, people, codes and tokens were made for the run. Each proof prints `CONTROL OK` first, then one
expected-against-actual line per case. Proof scripts stay in the export's `.temp_files/` and are not committed.

| ID | Check | Result |
| --- | --- | --- |
| F2520 | Sign-in codes: reuse, a second device, expiry, wrong-code limits | NOT REPRODUCED |
| F2521 | Codes and tokens in what the hub and the node write | NOT REPRODUCED |
| F2522 | A session that ended (from another session, by removing the person, by signing out) while its window is live | NOT REPRODUCED |
| F2523 | A member's and a viewer's session against owner-only commands and endpoints | NOT REPRODUCED |

### F2520: sign-in codes

Contract: `crates/agora-hub/src/signin.rs` (a code is single use and lasts 10 minutes, `enroll::CODE_TTL_MS`) and
`crates/agora-hub/src/password.rs` (5 free failures per address, then a lockout of 60 s that doubles up to 1 h; loopback is never
locked longer than 60 s and never by the global cap). `web.rs` treats a loopback request with forwarded headers as an unknown
address.

Command: `python3 -I .temp_files/prove_F2520_codes.py <agora> <dir>`, run twice, each time with a fresh hub per section. The expiry
case is `… <dir> expiry`, run detached twice.

| Case | Expected | Both runs |
| --- | --- | --- |
| A code used once | 200 | 200 |
| The same code again, same client | 401 | 401 |
| The same code from a second client (another user agent, forwarded) | 401 | 401 |
| A code used 10 min 20 s after it was made | 401 | 401 |
| Wrong codes from loopback in a row | 5 × 401, then 429 | `[401 ×5, 429, 429]` |
| Loopback lockout, measured with the owner's right code (which a lockout refuses before it is read, so the polls neither count nor spend it) | at most about a minute, then 200 | 200 after about 61 s |
| 20 wrong codes at once from an unknown (forwarded) address | at most 5 answered 401 | `[401 ×5, 429 ×15]` |
| The owner on loopback during that lockout | 200 | 200 |
| A right code from the locked unknown address | 429 | 429 |
| The unknown address's first lockout | about a minute | about 61 s |

The parallel burst got exactly the 5 free answers, so concurrent guesses did not get past the count. A first draft of the proof
shared one hub between sections. Its leftover failures made the loopback row read 4 and the owner's row 429. That was the proof's
own carry-over, not the hub's, and the per-section hubs above replaced it.

### F2521: codes and tokens in what the hub and node write

Contract: `signin.rs` header ("stored only as hashes, so a leaked database or log does not hold a usable credential"); Part 1's
check on Chromium's history and request URLs; `enroll.rs` (enrollment codes are hashed).

Command: `python3 -I .temp_files/prove_F2521_logs.py <agora> <dir>`, run twice. One run:
- one enrollment (`hub code`, `node enroll`), then `node run` connected to the hub;
- one sign-in (`hub login`, `POST /api/session`), then the token used for `GET /api/sessions` (200) and for the window's WebSocket
  upgrade, sent as the `agora.bearer.` subprotocol (`101 Switching Protocols`);
- `hub audit export`.

The search covered every file in the run's folder, 31 files: the hub folder with `hub.db` and its WAL, both homes with the node's
data and event log, the stdout and stderr of `hub run` and `node run`, and the audit export. It looked for the enrollment code, the
sign-in code and the token in these forms: as printed, without the hyphen, in lower case and URL-encoded, plus the token in upper
case. Control: the same search finds the sign-in code in the saved output of `hub login`. Both runs found none of the three in any
file.

Not covered: `connect.log` is the desktop app's (`apps/desktop/src-tauri/src/connectlog.rs`). By design it writes only the hub's
scheme, host, port and path, and its own tests cover that. The desktop app was not run here. A browser's history and request URLs
were Part 1's check.

### F2522: sessions that end while their window is live

Contracts:
- ADR-0067 rung 5 and `web.rs`: `DELETE /api/sessions/<id>` ends one of the holder's own sessions; its connection closes at the next
  check.
- `users.rs` `remove`: removing a person removes every session of theirs.
- `web.rs`: `DELETE /api/session` signs out.
- `server/client.rs`: a window whose access changed is ended at its next once-a-second check.

Command: `EVIDENCE_DIR=<dir> cargo test -p agora --test evidence_f2522_sessions -- --nocapture`, run twice. This is a temporary test
in the export only. It drives the terminal client (`agora_tui::client::Session`) and `curl` with the hub's CA pinned. Each case
starts from a window that has its snapshot, so its subscription is live.

| Case | Expected | Both runs |
| --- | --- | --- |
| The owner ends session 1 from session 2 | 200; session 1's subscription closes | 200; closed after 0.78 s and 0.81 s |
| Session 1's token afterwards, on a new connection and over HTTP | refused; 401 | refused; 401 |
| Session 2 afterwards | still signed in (200) | 200 |
| `agora hub user remove` for a member with a live window | the subscription closes, the token is refused on both paths | closed after about 1.0 s; refused; 401 |
| A viewer signs out with `DELETE /api/session` while their window is live | 200, then the same | 200; closed after about 1.0 s; refused; 401 |

Removing a browser is a different contract. In the window, "Remove browser" sends a signed `DeviceRevoke` (ADR-0061). That makes
each machine stop trusting the device's key, so its approvals stop working; it does not end a session (ADR-0081 keeps the owner's
local re-trust). That contract was checked with the existing end-to-end test, not with a new live probe:
`cargo test -p agora --test device_trust` (3 passed) includes
`the_hub_offers_devices_the_owner_decides_and_endorsements_and_revocations_are_verified_on_the_machine`. In it, a grant signed by a
device is accepted, then refused with `approval.signature_invalid` once the revocation reaches the machine.

### F2523: a member's and a viewer's session against owner-only commands

Contracts:
- `dispatch.rs` `route`, and the hub-answered handlers ahead of it in `server/commands.rs` `forward_command`. Pairing, releases,
  standby, the hub record, board recovery and GitHub actions each check the role first.
- `web.rs` and `signin.rs`: `/api/audit`, `/api/metrics` and `/api/password` are the owner's, and `/api/sessions/<id>` only names the
  holder's own sessions.

Same test and runs as F2522, on a hub started with `--metrics`, with one member and one viewer added with `agora hub user add`.

| Request, from a live member window and a live viewer window | Expected | Both runs, both roles |
| --- | --- | --- |
| `PairOpen`, `ReleaseList`, `StandbyGrantDraft`, `HubRecordDraft`, `BoardRecover`, `ShareItemList`, `BoardEdit` | `auth.forbidden` | `auth.forbidden` |
| `NodeUpdate`, `AgentPackageList`, `AgentSessions`, `AgentSignIn`, and `GrantCreate` (approval signing) to a machine | `auth.forbidden`, decided at the hub before any machine is asked | `auth.forbidden` |
| `GET /api/audit`, `GET /api/metrics`, `POST /api/password` | 403 | 403 |
| `DELETE /api/sessions/<the owner's id>` | 404 | 404 |
| `GET /api/sessions` | only their own session | one row, their own |
| The owner's session after all of it | still listed | listed |

Control: the owner's window got `ReleaseList` answered and the owner's `GET /api/audit` returned 200.

### Part 2 boundaries

- One hub on 127.0.0.1 on Linux, from main `12241499e`. No LAN address, proxy, Tailscale name or second operating system.
- The forwarded cases stand in for a visitor from elsewhere through a reverse proxy, using the `X-Forwarded-For` header that `web.rs`
  reads. A real proxy was not run.
- Passkey sign-in and the screen password were not probed live; this part sent only sign-in codes.
- No product code changed, so there is no regression test or fix. The proof scripts and the temporary test stay in the audit export.
