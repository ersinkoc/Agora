# Preview inspection: independent macOS verification

Date: 2026-12-04–05  
Reviewers: mac/agent-59, with independent readers, and mac/agent-66 for the follow-up

Task: t-1710

## Scope and current result

The web inspector, reviewed feedback, client delivery state and hub routing guard were checked against
[ADR-0152](../adr/0152-select-a-preview-element-and-send-feedback-to-an-agent.md),
[ADR-0153](../adr/0153-run-bound-preview-feedback-input.md) and the
[bridge contract](../specs/preview-selection-bridge.md).

The original client findings below are fixed and independently verified. No concrete defect was found in the hub guard at
`24a67ad9f`. Those checks preceded node activation. Later native, wire, terminal and actual browser Send results are recorded in
[activation evidence](#verification-scope-and-activation-evidence). The [fixed-candidate recheck](#fixed-candidate-recheck)
verified the original expiry, queue and responsive-state failures. A later signed local-control regression verifies the fix
for the remaining bounded pre-write retention case in [t-2427](#claimed-writer-regression).

Feature code and fixes were written on blackview and reviewed there before pushing. The reviewer used the shared macOS checkout
for checks and task-owned proof artifacts, preserving other sessions' edits. Frozen SDK/component exports were test inputs, not
additional checkouts. All browser fixtures used private profiles and synthetic data; clipboard tests replaced the browser API and
never accessed the system clipboard. No installed coding agent, account or live service was used.

## Checks before node activation

Browser checks used Chrome `158.0.8127.89` on macOS.

| Check | Candidate and result | Limit |
| --- | --- | --- |
| Schema compatibility and protocol tests | `22b717901`: 149 protocol tests; schema check against its actual parent passed | Published-message compatibility, not delivery |
| Signing and nonce prerequisite | `affab4f10`: signing-vector test and 24 node grant tests passed; independent canonical-byte/nonce-error review found no defect | Later bound authorization was not covered |
| Message validator | `733e47c2b`: 178 independent literal/runtime cases passed | Shape, primitives and UTF-8/JSON bounds; contract-text digest drift noted below; routing identity tested separately |
| SDK interaction and extraction | `67370f0f0`: 22 real cross-origin browser checks passed | Actual SDK with the Preview sandbox; no agent action |
| SDK boundaries | Same SDK: 36 additional checks passed | Real ports, malformed transfers, flooding/recovery, exact 2s/60s timeout boundaries and cleanup; virtual clock avoided a minute-long wait |
| Parent controller | 21 real cross-origin/native MessageChannel adverse cases passed | Wrong windows/origins/identities, unexpected ports, malformed data, duplicate results and already queued stale callbacks |
| Copy completion | `f34c5309d`: unchanged Copy, pending edit/omission, then a fresh exact Copy passed | Exact frozen component, documented dependency mocks; Send was mocked |
| Grant handling | `e35162fca`: actual-hook regression passed | Agent scope, no retained old body, no automatic resend on Allow, no status grant dialog |
| Receipt lifetime | `70c1d4987`: three actual-Pane cases passed | Backend/bridge mocked; pending and queued Switch app plus a Reload control |
| Full web suite | `6e9da580b`, including the grant fix: 3112 tests in 287 files passed in 73.38s with two workers; typecheck passed | Later receipt-layout fix separately checked above |
| Web browser flow | `f34c5309d`: build and full Copy-only flow passed; wide/phone screenshots inspected in both themes | An identified older relay binary was used; no active bound Send was claimed |
| Hub library and integration targets | `1d9106c94`, including `24a67ad9f`: 1126 library and 127 integration tests passed; zero failed, 20 existing tests ignored | Capability still disabled |

The SDK checks include ordinary buttons and links without activation, exact UTF-8 truncation, bounded sibling traversal, exclusion
of private/editable/hidden content, Escape, Enter/Space down and up, touch selection and restored normal interaction. Post-selection
SPA navigation still invalidates the retained context. Disposal removes gesture, navigation and port resources.

The parent-controller proof used the actual class, whose source SHA-256 was
`c1c0cbfe0e7aa846b29dab75a3933a8f15deabe63b7d015b96830f7ac767c722`. The 36-case SDK boundary proof hashed all three SDK modules before and after execution. The 22-case interaction proof used
frozen SDK exports and recorded the inspector hash at completion.
The validator artifact pins an earlier contract-text digest. Later documentation added development integration guidance and
clarified that unrelated unmarked window messages are ignored; the JSON message shapes and byte bounds did not change. The receipt
retains its provenance-drift warning, and receiver behavior was checked separately.

Before a MessagePort exists, a fixture cannot observe an ended reason; timeout/flood checks record this limit rather than inventing
a receipt.

## Reproduced defects and verified fixes

| Defect | Evidence and correction |
| --- | --- |
| Closed `<details>` text leaked into a visible ancestor's selection | A hidden sentinel appeared in the selected text. `67370f0f0` limits the closed subtree to its rendered summary within the shared traversal budget. The failing browser case now passes. |
| App activation preceded click selection | A CTA's `pointerdown` changed history, ended inspection, then its ordinary click ran. The same issue affected Enter/Space release. `67370f0f0` guards the whole cooperative gesture; pointer, keyboard and touch regressions pass, and normal interaction returns afterward. |
| Pending Copy reported success for an edited note | A deferred write followed by text omission or instruction editing produced “copied” beside different feedback. `f34c5309d` checks the current reviewed representation before reporting completion. Both original races and a fresh Copy pass. |
| A retained instruction was hidden in the app chooser | The instruction survived in state but its editor was omitted. `f34c5309d` renders the stale editor without page context. |
| Grant approval silently resent feedback and lost its receipt | The actual grant hook asked for node scope, resent the original bound body on Allow and discarded a QUEUED result while the caller remained refused. `e35162fca` asks for the destination agent and exact command, retains no old body and requires an explicit reviewed Send after permission. |
| Switch app discarded pending/queued delivery state | Moving Review between different parents remounted Delivery. Two failing Switch app cases and a passing Reload control isolated the cause. `70c1d4987` preserves the device-keyed review position; the original receipt and status action survive, and a second Send requires explicit review reset. |

Production regressions include the
[gesture browser fixture](../../scripts/e2e-preview-inspection-gestures.mjs),
[review/Copy browser fixture](../../scripts/e2e-preview-inspection.mjs),
[grant hook tests](../../apps/web/src/net/useGrantFlow.test.tsx) and
[receipt lifecycle test](../../apps/web/src/components/previewFeedbackLifecycle.test.tsx).

The independently reproduced old failures and corrected results remain in task-owned ignored artifacts under
`.temp_files/preview-implementation/`. Relevant records are `sdk-browser-733e47c2b-findings.json`,
`sdk-browser-67370f0f0-pass.json`, `copy-race-receipt.json`, `copy-race-fixed-receipt.json`,
`listener-grant-autoresend-proof.json`, `listener-grant-fixed-proof.json` and the
`receipt-proof-ui-lifecycle-red-*` / `receipt-proof-ui-lifecycle-fixed-*` records. Source hashes and mock boundaries are included.

## Hub boundary before node activation

The hub verifies the current user's trusted signing key, recomputes the digest of the exact text, binds source/run/input/deadline,
and requires that the active forward belongs to the verified signer. This proves the opener device; no extra WebSocket-session
entry requirement was introduced. Status does not require the old run to remain live. Routing uses the current node link's
capabilities, both commands bypass the outer idempotency cache, and audit records bounded identifiers rather than text or its
digest. Refused source references receive no verified-forward audit field.

The prepared runtime proofs were subsequently executed against activation `dd90fcebe`; results and remaining findings are below.
Earlier helper-only PTY selfchecks do not establish node delivery.

## Adapter prerequisite and component cost

On `a41eb0bc8`, including `c905106c3` and `f2da02e51`, native macOS checks passed 459 adapter/test-agent tests (two existing
ignored) and 179 protocol/i18n tests. The schema check against the actual parent of the error-code change passed. Independent
writer review found no concrete defect: the caller guard runs without the pending lock; timeout/detach is checked again before
writing, and `InputRefused` writes zero bytes. Run/epoch/policy checks remain the node caller's responsibility. Errors after writing
starts do not prove zero-byte refusal.

The exact `70c1d4987` delivery component was measured with production React and 420 samples across three repeats after warmup.
The fixture verified every eligible option and preservation of the pinned selection during single-agent updates. Source SHA-256:
`3a01e994a24cb0b2db15746728f2353849a0d895a63ff143dbc7a7b534975468`.

| Agents | Mount p95 | Single-agent update to commit/layout p95 | Maximum update |
| --- | --- | --- | --- |
| 500 | 3.4 ms | 3.4–3.6 ms | 3.9 ms |
| 1000 | 4.3 ms | 5.5–6.4 ms | 7.0 ms |

No long tasks, browser errors or send/status calls occurred. These are isolated component commit measurements with documented
native-button/label mocks, not paint, terminal-input or whole-window budget certification. The full finite option list is rebuilt;
cost increases with fleet size. The measured cases do not justify another implementation. Production Profiler callbacks were
confirmed disabled; development Profiler measurements are retained separately in the local proof records.

The published test-agent terminal helper at `c905106c3` also passed five owned-PTY sanity cases, with source and binary hashes unchanged and all five children reaped. This checks the helper program only, not the node delivery path.

## Verification scope and activation evidence

The earlier client, SDK, hub and adapter-prerequisite checks in this report cover their listed candidates before node activation.
The capability was disabled for those checks, and their Copy-only results do not establish node delivery. The report now also
includes independent macOS execution of activation `dd90fcebe` at `abc0bc32b` (intervening changes were documentation only).
At activation, t-2104, t-2108 and the responsive-state defect in t-1726 were open.

All integrated delivery and browser proofs used private synthetic projects, sessions, keys and the public test agent. No installed coding agent, account
or live service was used. Browser clipboard checks replaced the API; they did not access the system clipboard. Chrome was
`158.0.8127.89`. These results do not replace verification of the fixes on their eventual source and binaries.

| Check | Executed result | Evidence under `.temp_files/preview-implementation/` |
| --- | --- | --- |
| Native node gate | 1616 passed, zero failed, 11 existing ignored across 78 targets; 501.66 s | `activation-node-native.json` |
| Focused native gates | Four hub tests, five CLI capability tests and Node/Hub all-target Clippy with warnings denied passed | `activation-focused-native.json` |
| Build and web gate | Fresh CLI/test-agent build, regenerated web bindings, typecheck and private production build passed | `activation-build.json`, `activation-web-build.json` |
| Signed adapter integration | Eight independent wire checks passed against the actual hub/node and public test adapter | `receipt-proof-run-8xZCVN/report.json` |
| Signed terminal integration | Five actual-node/public-test-agent PTY cases passed | `receipt-proof-terminal-run-r5MqP4/report.json` |
| Browser Send | Wide and independent 390 px Select/review/Grant/Send/Delivered runs passed; one matching fake echo per send | `ui-send-activation.json`, `ui-phone-send-activation.json` |

The adapter proof independently constructed canonical P-256 bytes, read authoritative Snapshot run IDs and waited for the matching
PreviewChanged source. It verified exact Unicode/LF/TAB text and acknowledgement, explicit Status, three exact retries producing
one prompt, same-key corrupted-auth refusal, changed-text/input-ID conflict and zero adapter prompts for CR/ESC/DEL/NUL/C1.
An owned fake-process crash changed the run; queued old-run input cancelled, stale input could not reach its replacement, and a
fresh input reached the new run. Revoking the signer refused retry and Status. Its recording wrapper forwards requests to the
public fake adapter; independent input/acknowledgement records and wrapper source hashes are in the receipt. Cleanup had no errors.

The PTY proof observed exact UTF-8/LF/TAB bracketed paste plus one CR, once. Busy input wrote zero bytes and cancelled when its
original run stopped; an unframed composer refused admission with zero bytes. Dialog/interrupted cases retained only the framed
body, without CR, and returned Unconfirmed. These cases exercised node delivery, unlike the earlier helper-only PTY selfchecks.
All five private-stack cleanups completed without errors.

The browser runs exercised real cross-origin selection, exact review/Copy, omission and invalidation, an explicitly chosen agent,
an agent-scoped grant, explicit review/Send after Allow, Delivered and a single fake echo. Both themes were inspected for wide and
phone selection and for wide/phone Delivered. The independent phone run passed in 23.62 s. This does not establish receipt
persistence when crossing the desktop/phone breakpoint; that separate failing case remains open below.

The shared public fake binary was rebuilt by the parallel native suite. Browser/PTY execution therefore used the immutable
`bin-activation/` pair; browser manifests record unchanged before/after hashes. The main binary SHA-256 was
`bb9f4aae83369be80318a0dd21bab4eebcb19f3d93ab95dc0791a52043292996`; the copied fake was
`845e8003d9676246eb8882f1fa76a696d324d48ec1de4568552d7408c4b5e80f`. The earlier adapter-wire run recorded a different
public-fake build (`db737abcc4977df0113eaf3d0eee0d0ee47b968ffdcfb6c91f8b92cd58757b97`); these were not one identical binary pair.

## Findings from the activation candidate

| Finding | Independent evidence and required verification |
| --- | --- |
| t-2104: expired authorization renews trust | Authentic expired submit and Status returned `approval.expired` while extending an endorsed device from one day to 90 days. Reject lower expiry before the renewing verifier; independently rerun both cases after the fix. |
| t-2108: cancelled terminal input retains payloads and workers | Blocked input jobs retained 32→64→96 expired 64 KiB payloads, delivery workers and typing holds, including after receipt eviction, while falling outside active 8/32 budgets. Cancellation must release pending ownership; verify that late callbacks write nothing and started writes remain uncertain. |
| t-1726: desktop/phone transition loses local delivery state | At a fixed Preview route, desktop→phone→desktop after Delivered discarded the instruction and receipt. No automatic resend occurred: the transcript remained one author message/one fake echo. Preserve device-scoped instruction and delivery ownership; continue invalidating page context and destination choice. |

The t-2104 executable uses the exact extracted `verify_bound_action` method in a documented Grants field-holder wrapper, linked
to real NodeApprovals, DeviceTrust, DeviceLimits and P-256 verification. It does not claim an intact ControlContext/socket proof.
Source SHA-256 was `6f61f4bdcd2bdb5a61d157f138ac2d0decadabc3a3cf5e1cd3ebc90a0d712fba`; the method, linked-library hashes and
isolated trust-store outcomes are preserved in `expired-trust-renewed/proof.json`.

The t-2108 executable uses verbatim InputLine/Receipts extracts, logical receipt time, synthetic wire/error shapes and documented
callback/Typing stand-ins. It does not run ControlContext, signature verification, a PTY or a hub. Each line held at most four jobs,
below LINE_JOBS=16; a fixed terminal set is still bounded per line, so this is not a claim of unlimited memory on one line. Expired
callbacks wrote nothing; releasing the blockers dropped every payload/hold and joined all workers. Exact production/extract hashes
and results are in `retention-source.json` and `retention-proof-receipt.json`.

## Fixed-candidate recheck

On macOS, the synthetic checks were repeated at `fd6a5f34b`, including `aac23fef2` (expiry), `51daad25f` (terminal queue)
and `3509f8535` (responsive state). The runs used a fresh production web build and a pinned copy of the freshly built
`agora` and public fake-agent binaries. The binaries and browser fixture hashes matched before and after the runs.
The browser used a private profile and only loopback fixtures.

| Check | Result |
| --- | --- |
| Native | 26 node and 11 hub library tests matched by the `bound_` filter passed. This includes the real local-control PTY test that checks an expired queued note releases its typing hold before the earlier job unblocks and writes zero bytes. |
| Web | Typecheck, production build and all 3,194 tests passed. Five gesture cases passed in Chrome 158.0.8127.89. |
| Signed adapter and PTY | Eight adapter wire cases and five terminal wire cases passed, including explicit Status after adapter acknowledgement, run changes, and exact terminal framing. |
| Browser delivery | Select, review, Copy, scoped Grant and explicit Send passed. The note and its receipt survived desktop → 390 px → desktop. The page selection and target choice cleared, and the transcript showed one submitted note and one fake echo. The receipt screenshots were checked in both themes at both widths. |
| Trust expiry | The independent exact-method proof renewed trust for expired Submit and Status on the parent of `aac23fef2`. On the fix, authentic expired actions returned `approval.expired` without renewal, corrupt actions failed verification, and fresh signed controls still renewed trust. |

The recheck found one bounded t-2108 case (t-2427). A direct PTY write can hold the input writer mutex while a dequeued Preview callback
blocks at `InputHandle::write_generation`, before `Receipts::begin`. At expiry, Status returns Cancelled, but the callback
retains the note and the delivery worker past the ordinary ten-minute receipt window until the lock clears. The existing
per-run and per-node budgets continue to count that worker. Releasing the writer drops the payload, and the expired callback
writes zero bytes. The deterministic proof uses verbatim `InputLine`, `Receipts` and `wait_for_line` extracts, with a synthetic
clock and an in-process writer that holds the actual input writer lock. The integrated PTY tests cover the original queued case.

Receipts, exact source extracts, logs and screenshots are in
`.temp_files/preview-implementation/t1710-recheck-runs/`. The remaining case is recorded by `claimed-expiry.rs` and
`claimed-expiry.log`.

## Claimed writer regression

The t-2427 regression submits signed feedback through the local control socket to a real PTY running the public fake agent.
A test thread holds the same writer mutex as direct input. The test observes the line claiming the queued input and checks
that expiry releases the typing hold while the writer is still blocked. Status is Cancelled, and the terminal receives no
expired bytes. Once the writer unblocks, a fresh note reaches the fake agent in exactly one bracketed paste and one Enter.
The test failed at the typing-hold assertion on `1931d1d7e` and passed with the fix.

The node checks for expiry, shutdown and run replacement while waiting to read the writer's generation. It starts the receipt
only once it can acquire the writer and the generation still matches. A new write attempt during review still prevents Enter.
