# Evidence audit of 2026-12-04: ADR-0153's hub slice (24a67ad9f), the adapter writer guard (c905106c3), the error codes (f2da02e51)

Date: 2026-12-04

## Who read what

Assigned by blackview/agent-113, who set the claims. Read by blackview/agent-86, which wrote none of the three (all agent-187's,
reviewed by agent-113, tested on a Mac by mac/agent-59): `agora-hub` `server/bound_feedback.rs` (`check`), `server/commands.rs`,
`dispatch.rs`, `router.rs`, `audit.rs`, `preview_net.rs`; `agora-protocol` `bound_prompt.rs`; `agora-adapters` `host.rs`
(`prompt_checked`, `write_loop`).

## Method

As in `2026-12-04-evidence-audit-replication.md`. The hub claims were driven through real windows: a temporary in-crate test in a
clean export of HEAD (never in the shared folder) served each person through `serve_client_as` over a duplex stream, with synthetic
P-256 devices `d` and `e` registered for the owner, stand-in node links (`router().register_with_capabilities`: `target` offers
`agent.prompt.bound.v1` and records what reaches it, `nocap` does not) and source forwards on `source` (ours by `d`, another device's,
an expired one, a closed one). 25 checks, all passing, with a control for each refusal. The writer guard was read with the commit's own
unit test.

## Findings

None.

## Claims checked that hold

- **H1: only an unscoped owner's window submits or looks up.** A member, a viewer and an owner limited to some projects each get
  `auth.forbidden` (`dispatch::route`, then `bound_feedback::check`); the unscoped owner's valid submit is forwarded once, with its
  `idempotency_key` cleared (only the node's authenticated receipt deduplicates). No other hub path carries the two commands.
- **H2: a signature by one device cannot be replayed for another agent, run, input or text.** The signed bytes are domain-separated
  (`agent-prompt-bound-v1\0`, `agent-prompt-bound-status-v1\0`) and length-prefixed, binding node, agent, run, input, the text's SHA-256,
  the source's presence, node and forward, nonce and expiry. Replayed onto another text, run, input (its nonce made to match), agent or
  node, or with a source added: `approval.signature_invalid`. The nonce must equal lowercase `hex(input_id)` (for an input `ab…`, `abab…`
  passes and `ABAB…` signed so is refused; a nonce other than the input's is refused). A signature by `e` named as `d`'s, a status
  signature used for a submit, an expiry over five minutes ahead and a past one are refused.
- **H3: a source forward must be live and the signing device's.** Ours passes; another device's is `auth.forbidden`; an expired one, a
  closed one (a closed forward leaves the hub's table) and our forward id on another node are `preview.unknown`.
- **H4: nothing routes to a node that does not advertise `agent.prompt.bound.v1`.** A valid signed submit to `nocap` is
  `protocol.capability_missing` and nothing reaches its link; the router reads the capability of the node's current link.
- **H5: the audit row never holds the text.** The 22 rows written (refused and forwarded) hold neither the text nor its digest; a
  forwarded row's action is `AgentPromptBound[run_id=…,input_id=…(,source_node_hex=…)]` with the verified forward id, a refused row's the
  bare command name.
- **H6: the writer writes nothing after a revocation that lands between enqueue and write.** For a checked prompt the writer runs the
  guard right before writing: a refusal fails the request with no byte written, and a caller that timed out or detached during the
  check is skipped.

## Residuals

- **H6, check then write.** The guard runs outside the writer's lock and the write follows it: a revocation landing in the
  microseconds after the guard said yes is not seen. Closing that would hold the trust check's lock across a pipe write that can block.
- A refused request's row names the device id its unverified authorization gave (`requested_device_id`); the row says it was asked,
  not verified.
