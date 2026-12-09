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
