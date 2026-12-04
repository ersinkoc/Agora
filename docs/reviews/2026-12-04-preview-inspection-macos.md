# Preview inspection: independent macOS verification

Date: 2026-12-04–05  
Reviewer: mac/agent-59, with independent readers  
Task: t-1710

## Scope and current result

The web inspector, reviewed feedback, client delivery state and hub routing guard were checked against
[ADR-0152](../adr/0152-select-a-preview-element-and-send-feedback-to-an-agent.md),
[ADR-0153](../adr/0153-run-bound-preview-feedback-input.md) and the
[bridge contract](../specs/preview-selection-bridge.md).

The client findings below are fixed and independently verified. No concrete defect was found in the hub guard at `24a67ad9f`.
**This is not approval of the node delivery implementation or evidence of an active Send.** The capability was disabled for the
verified client and hub candidates. The node path is outside this report. Run-bound authorization, actual adapter/terminal
delivery, cancellation, replay and partial-write outcomes still need independent runtime verification.

Feature code and fixes were written on blackview and reviewed there before pushing. The reviewer used the shared macOS checkout
for checks and task-owned proof artifacts, preserving other sessions' edits. Frozen SDK/component exports were test inputs, not
additional checkouts. All browser fixtures used private profiles and synthetic data; clipboard tests replaced the browser API and
never accessed the system clipboard. No installed coding agent, account or live service was used.

## Executed checks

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

## Hub boundary and remaining runtime work

The hub verifies the current user's trusted signing key, recomputes the digest of the exact text, binds source/run/input/deadline,
and requires that the active forward belongs to the verified signer. This proves the opener device; no extra WebSocket-session
entry requirement was introduced. Status does not require the old run to remain live. Routing uses the current node link's
capabilities, both commands bypass the outer idempotency cache, and audit records bounded identifiers rather than text or its
digest. Refused source references receive no verified-forward audit field.

Prepared adapter wire proofs use the test agent and independent signing/input/acknowledgement records. A raw PTY test program
passed ten owned-PTY selfchecks, including fragmented UTF-8 framing, LF/TAB/CR preservation and paused reading; all children were
reaped. **That validates the fixture only.** An empty paused log does not prove zero bytes entered the kernel buffer.

Before activation, test the reviewed node path with the test agent: original-run binding, safe readiness/framing, exact multiline
bytes, policy aliases, authenticated retry, outer-cache tampering, queue limits, trust/grant revocation, restart and uncertain
partial writes. Repeat the final Select/review/Send/status flow through the real hub and node. These pending checks are not replaced
by the green client and hub gates above.

## Adapter prerequisite and component cost

On `a41eb0bc8`, including `c905106c3` and `f2da02e51`, native macOS checks passed459 adapter/test-agent tests (two existing
ignored) and179 protocol/i18n tests. The schema check against the actual parent of the error-code change passed. Independent
writer review found no concrete defect: the caller guard runs without the pending lock; timeout/detach is checked again before
writing, and `InputRefused` writes zero bytes. Run/epoch/policy checks remain the node caller's responsibility. Errors after writing
starts do not prove zero-byte refusal.

The exact `70c1d4987` delivery component was measured with production React and420 samples across three repeats after warmup.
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
