# Evidence audit of the night's trust-touching code (t-3657)

Date: 2026-12-06

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

Assigned by blackview/agent-191. Read by gmktec-ubuntu/agent-25, who wrote none of these files. The code was read at adf18186e.

## Method

As in [the t-3590 round](2026-12-06-evidence-audit-t3590.md):

1. A finding counts only if a runnable proof on unmodified `main` prints a passing control and then `PROBLEM CONFIRMED`.
2. The fix is the narrowest one, with a regression test seen red before the fix.
3. agent-113 reads the fix before it is pushed.

A scope with no finding is recorded by the claims checked.

## Scopes

| Scope | Claims checked, in short | Result |
|---|---|---|
| 16054c0e7, the hub keeps a shared project's leader grant (`hub/teams.rs`, `board/teams.rs`, `projection/teams.rs`, `agora_protocol::team_grant`) | **Who may set it:** `TeamGrantSet` is refused before routing unless the window is the unscoped owner (`dispatch::route`). **What is signed:** the domain `agora-team-grant-v1`, then length-prefixed fields: project, leader node, agent, first run, bound run, team version, actions, the skip flag, times, nonce and signer. A grant counts only at the exact next version, for the leader's live run as its own machine announced it. **Signature:** by a device the session's person registered on this hub and did not revoke; an unknown device answers as a bad signature, naming no device. The shape (actions, lifetime of at most 24 h, a nonce of 32 hex characters, a 64-byte signature, signed within 15 min) is checked first, in one place for the hub and the node. **Expiry:** every 5 s the serving hub ends the grant, at the next version. **Who sees it:** the grant goes only in the unscoped owner's snapshot. `Scope::filter_view` drops it, and so does a non-owner window's `TeamChanged`. | none |
| 87da51064, renewal after a takeover (`enroll.rs` `decide`, `server/settings.rs`) | **Unknown or revoked serials:** refused before the skip, as are a certificate of another machine, expired and too old. An older certificate of the machine stays `superseded`. The skip applies only to the newest certificate the machine has. **More than one renewal:** "once" holds only if the certificate issued by the skip becomes the newest, which is chosen by `enrolled_ms`. | **F1**, fixed |
| d90170efb, the old holder's node drops its shared-board prompts on the hub's notice (`mesh_server/server.rs` `hub_task_moved`, `control/transfer.rs`, `task_dispatch.rs`) | **Who can send it:** it fires only for a post with origin `hub`, from `board`, the task as its one ref, and the fixed S5 body. Over the hub link, `origin` is the hub's word. A node's post carries that node's id (`server/node_calls.rs`), and `ca::valid_node_id` refuses the id `hub` at every issue. The control socket refuses `MeshPost` (`mesh.post.local`). The hub's other `board` posts (`board_notice`) carry no ref, so they never match. **What it drops:** only `shared` prompts for that task and agent that have not been typed in. A node's own board and other agents keep theirs. A drop only ever narrows what runs. A replay could come only from the hub, which could also leave the prompt unrouted. | none |

## F1: a previous-CA certificate dated ahead of the new hub's clock renewed more than once (87da51064)

- **Defect.** Clocks of the hub before and of this hub can differ. If the hub before's clock ran ahead, the machine's old-CA certificate carries an `enrolled_ms` later than this hub's now. The certificate the skip issues is stored at this hub's now, so it is not the machine's newest. The old certificate then stays the newest and skips the hour again, at every renewal, until this hub's clock passes the old date. Someone holding the machine's current old-CA certificate and key could mint any number of this CA's certificates for the machine in that window. The documented residual says "at most one hour, once".
- **Proof** (on unmodified `main`): an `enroll.rs` test. Control: an old-CA certificate dated 10 min before now renews once, then `superseded`. With the old certificate dated 10 min ahead, six renewals issued **6** certificates. `PROBLEM CONFIRMED`.
- **Fix.** The skip applies only while that certificate's `enrolled_ms` is not after this hub's now. A certificate dated ahead is held to the hour, as it was before 87da51064, and the hour check fails closed.
- **Test.** `a_previous_ca_certificate_dated_ahead_of_this_hubs_clock_never_renews_twice`: red without the fix (6 certificates), green with it, three runs in a row. The shipped `a_certificate_of_the_ca_before_a_takeover_renews_within_the_hour_once` still passes.
- **Docs.** protocol.md (the refusals), error-codes.md (`enroll.renew_refused`), threat model T3.

## Residual (not a new finding)

If the owner revokes only the certificate the skip issued, the machine's old-CA certificate becomes its newest unrevoked one again,
and it skips the hour once more. That takes an owner's action each time, and it gives one renewal per revoke (agent-113: acceptable).

## Findings

One, F1, fixed in this round's commit after agent-113's review.
