# 0153. A selection bridge and run-bound input for reviewed Preview feedback
Status: Accepted
Date: 2026-12-04

Accepted: 2026-12-04. The maintainer selected "Şema eklerini onayla ve uygula" in the explicit ADR-0153 schema approval question,
which linked the concrete contract at `cac93f2eb`. This satisfies the schema gate retained by ADR-0152/A. The reserved tag correction
below changes only allocation, not message semantics; it was checked with the coordinator before recording acceptance. No published
schema or runtime changes with this approval record.

## Context

ADR-0152/A chooses an opt-in development inspector and **select, review, send to a chosen agent** in the web client. Tool discovery
already landed in `f8b21eda8`. The existing cross-origin frame cannot expose DOM directly; the app bridge needs a bounded versioned
contract. The destination also needs a run-conditional input operation: today's `AgentPrompt` and `TerminalInput` name no expected
run, and terminal `AgentPrompt` uses raw `type_prompt`, so neither is a safe fallback for this feature.

The node already owns a 16-byte run identity (`Supervisor::live_run_id`/`process_run_id`), and `AgentStarted.run_id = 9` already
publishes it. `AgentSnapshot` does not carry it. A session id, PID, display name or agent id cannot substitute for the live run.

## Proposed additions (append only)

Approve the version-1 JSON selection contract in [preview-selection-bridge](../specs/preview-selection-bridge.md), with its source of
truth at `schema/preview-inspection/v1.json`, valid/invalid golden fixtures and a dependency-free SDK/host validator. That bridge
reports one bounded untrusted selection after an explicit parent gesture. It has no hub, agent, terminal or clipboard action.

Append these protobuf members. The tags were checked against Proposed ADR-0086 Amendment C, ADR-0039 Amendment E and ADR-0147
Amendment A; agent-113 reserved CommandRequest 186/187, CommandOk 84 and AgentSnapshot 59 for this contract on 2026-12-04. The earlier
proposal's 184/185, 82 and 57 collided with those pending allocations. Published messages, field meanings and fixtures are unchanged.

```proto
// In CommandRequest.command:
AgentPromptBound agent_prompt_bound = 186;
AgentPromptBoundStatus agent_prompt_bound_status = 187;

// In CommandOk.result:
AgentPromptBoundReceipt agent_prompt_bound = 84;

// In AgentSnapshot:
bytes run_id = 59;

message PreviewPromptSource {
  string node_id = 1;
  string forward_id = 2;
}

message AgentPromptBound {
  string agent_id = 1;
  bytes expected_run_id = 2; // Exactly 16 bytes.
  bytes input_id = 3;        // Random 16 bytes, stable for an exact retry.
  string text = 4;           // Exact reviewed UTF-8, at most 64 KiB.
  DirectoryAuthorization authorization = 5;
  PreviewPromptSource source = 6; // Optional, signed audit metadata only.
}

message AgentPromptBoundStatus {
  string agent_id = 1;
  bytes expected_run_id = 2; // The original run, even after it ends.
  bytes input_id = 3;
  DirectoryAuthorization authorization = 4;
}

message AgentPromptBoundReceipt {
  bytes input_id = 1;
  string agent_id = 2;
  bytes run_id = 3;
  enum State {
    STATE_UNSPECIFIED = 0;
    QUEUED = 1;
    DELIVERED = 2;
    CANCELLED = 3;
    UNCONFIRMED = 4;
  }
  State state = 4;
  uint32 queue_len = 5;
  ErrorInfo error = 6; // Stable code/parameters, never submitted text.
}
```

The capability is `agent.prompt.bound.v1`, negotiated on both the hub-window and current hub-node link. The node's published
capability generation, not a stale buffered announcement, determines availability. A missing capability/run or unsupported delivery
keeps the UI Copy-only. A new node must not advertise this capability until its authorization, receipt and safe-delivery paths exist.

Snapshot field 59 is the node-authored identity already carried by `AgentStarted`; empty means no known live run. Carry it through
snapshot projection and the client view/model. Preserve identity for the same held process and replace/clear it on actual run
replacement/exit. The UI captures the reviewed destination's run and never refreshes that expected run silently.

## Actor, source and policy

First release: the authenticated unscoped owner only, with ordinary destination-agent access. A member/viewer does not gain a
Preview or input action. The hub's owner check is additional to the node's trusted-device signature and normal grant/policy checks.

When `source` is present, the hub resolves that active forward in its existing Preview state and requires the current owner/opener
device, as entry does. It authorizes no new entry, read, capture or loopback connection. The target node treats the fields as signed
audit metadata, never dereferences them or performs a cross-node lookup, and does not treat the page's text as authenticated truth.
A direct local caller cannot use this field as proof of source access; only the routed hub validates that source reference. The
node authenticates the local caller and signature under its ordinary local-control policy either way.

Register `agent.prompt_bound` as an authorization alias of `agent.prompt`, with its real agent/project subject resolved on the node.
For adapters, an existing exact `agent.prompt` restriction still applies. For terminals, join the terminal-input effect class so
existing `terminal.input`, `agent.prompt` and `task.dispatch` restrictions still apply. New operation names must never evade an old
exact-name or effect-class policy. Status reads require the original signer, ordinary current destination access and that receipt;
they do not require the old run to remain live and grant no Preview access.

## Signature, idempotency and bounds

Reuse `DirectoryAuthorization` with separate signing domains `agent-prompt-bound-v1` and `agent-prompt-bound-status-v1`, using the
existing length-prefixed canonical-field encoding and P-256 verification. A submit signature binds, in order: destination node,
agent, expected run (raw 16 bytes), input ID (raw 16 bytes), SHA-256 of exact reviewed text (raw 32 bytes), source-presence marker,
source node/forward (empty when absent), nonce and expiry. The presence marker is ASCII `0`/`1`; expiry is canonical unsigned decimal
ASCII, without leading zeroes. The device id selects the verifying key as in existing signed actions.
The source marker distinguishes absence from an invalid empty source object. Golden signing vectors pin the exact bytes.

Submit requires `authorization.nonce == lowercase_hex(input_id)`. Status signs destination node, original agent/run/input ID,
fresh nonce and expiry in its separate domain. Both have an expiry at most five minutes ahead. Submit expiry is also the delivery
deadline, so a busy agent does not keep an indefinitely valid input approval. A grant never replaces a per-action signature.

Verify in the control handler, including direct local-socket use, not only in the uplink wrapper. Use the existing durable spent-nonce
protection. Exclude both commands from the outer `CommandRequest.idempotency_key` short-circuit cache: it runs before execute/auth
and could return a stale queued status. Always verify signature, current trust and applicable scope/policy first. Deduplicate only
through the authenticated input receipt, before spending an exact retry's nonce again.

Distinguish a known spent nonce from nonce-store capacity/I/O failure; the current boolean helper cannot express that distinction.
Store/full/admission failure refuses before enqueueing or writing anything. Only a positively known spent input without its receipt
may be an unconfirmed earlier submission. Do not treat every unsuccessful nonce write as a previous accepted input.

Index receipts by original signing device and input ID (the destination node is implicit). Store and compare original agent/run,
content digest, source and deadline; reuse of an ID with different content or destination refuses as a conflict. An exact retry
resends the original authorization and expiry; it cannot refresh them to extend a queued or uncertain submission.

Bound the queue to eight pending inputs per run and 32 per node, subject to the existing stricter input budgets. Receipts retain at
most 256 terminal outcomes per node for ten minutes; active queued entries are retained until their deadline. Do not evict an
unexpired receipt to admit another input: admission refuses when bounded receipt/queue state cannot be kept. A terminal receipt retains bindings
and outcome, never the text; text is released at delivery/cancellation.

After node restart, a spent input nonce without a recoverable receipt yields an unconfirmed outcome and never another enqueue.
Receipt expiry or an unknown outcome is not permission to resend automatically. The person may copy/review a fresh note, knowing the
previous outcome is uncertain. This first version does not promise durable queued input across node restart.

## Admission, queueing and actual delivery

Under the supervisor lock, validate the actual live run, launched kind, current permissions/device trust, deadline and supported
delivery mechanism, then reserve its input slot. Keep expected run, input ID, digest, signing device, source, applicable authorization
and actual runtime handle with the queued input. Do not retain only a lookup by agent id.

At actual delivery recheck run/runtime, expiry, trust/scope, applicable grant and readiness. Lifecycle changes cancel queued input;
late callbacks can neither deliver into nor update the receipt for a replacement run. An accepted busy-agent queue retains the same
expected run throughout. The input slot covers paste and submission so other input/mesh notices cannot interleave them. Recheck the
same runtime before writing and before Enter; once a write may have happened, uncertainty is not reported as a clean cancellation.

Adapter delivery is bound to the actual adapter session/epoch and uses supported queue/acknowledgement behavior. Terminal delivery
requires a node-verified launched coding-agent kind, supported manifest readiness and bracketed-paste framing that is actually on.
Shell and Shell-hosted agents are ineligible even when a `runs_inside` hint displays Claude or Codex: that run identifies the shell,
not the inner coding process. An unknown kind/readiness, raw shell, missing framing or unsupported adapter is Copy-only.

Reject CR, ESC, DEL and other C0/C1 controls except LF/TAB before any byte; do not strip/normalize reviewed text. Do not use raw
`type_prompt` or the permissive `Unknown && !detects` readiness case. `paste_prompt` can supply framing plumbing but not the missing
identity, readiness, grant or lifecycle checks. An implementation without those checks cannot advertise supported delivery.

## Outcomes and retention

- `QUEUED`: admitted and waiting; not a claim that the agent received it.
- `DELIVERED`: the supported adapter accepted it, or framed terminal submission completed; not a claim it was processed.
- `CANCELLED`: admitted input was cancelled before bytes/adapter submission, with a stable reason.
- `UNCONFIRMED`: partial write, interrupted submit, adapter no-answer or a restart lost the receipt; never auto-retry.
- `STATE_UNSPECIFIED`, unknown enum values, missing/mismatched IDs and absent receipts never mean success.

Pre-admission refusal is an ordinary command error. After admission, receipt state and safe error parameters explain the outcome.
Proposed new stable codes are `agent.run_changed`, `agent.prompt_unsupported`, `agent.input_conflict` and `agent.input_unknown`;
reuse existing authorization, capability, expiry, not-ready and queue-full codes where their meaning fits. APIs return no human
explanation; EN/TR Fluent strings render the outcome.

Status lookup is on explicit user request, coalescing any concurrent refresh of this one receipt. It reads no text. Do not add a
periodic poll or a payload-bearing event: repeated read commands otherwise crowd Activity, as PreviewList previously did. A queued
receipt says queued until refreshed; it never invents a delivery. Changing a destination or retrying after uncertain delivery
requires a fresh explicit review/Send.

Do not store text or screenshots in a new hub record, log or event. Audit actor, destination/run, input ID, verified source reference
when routed, and outcome only. Ordinary agent-conversation retention remains visible to the person before Send. Rejected/unknown
source references are not logged as verified; direct-local metadata is explicitly unverified.

## Checks and build order

1. Add JSON/protobuf schemas, generated bindings, valid/invalid fixtures and signing vectors; never rewrite published fixtures.
2. Verify snapshot/event run parity and capability generation; missing/old versions remain Copy-only.
3. Implement bounded receipts, signatures, policy aliasing and node-run binding, with synthetic/fake-agent delivery tests.
4. Implement the opt-in inspector and reviewed UI through the versioned bridge, then integrate the new Send path.
5. Independent review before push: this touches untrusted page input, authorization and terminal submission. Run affected Rust/web
   checks plus schema/docs gates. Benchmark any change to input/runtime hot paths; it may not delay terminal input.

Required zero-byte refusals cover wrong/missing/replaced run, a queued restart, stale callbacks, expired/revoked trust or grants,
Shell-hosted agents, no framing/readiness, unsafe controls and conflicting IDs. Also test exact multiline bytes, concurrent input,
valid retry without duplicate input, restart replay, receipt eviction/uncertainty, every policy alias, another opener's forward,
old/missing capabilities, missing snapshot identity, outer idempotency-key collisions/tampering/stale status and all bridge fixtures
in the companion contract. No real sessions or tokens.

## Decision record

The maintainer explicitly approved the append-only protobuf additions, `agent.prompt.bound.v1`, the signing domains and version-1
JSON bridge schema as the implementation contract for ADR-0152/A. The separate desktop Preview transport, HTML rewriting, a node-owned
browser, role widening and raw terminal fallback remain outside this decision.
