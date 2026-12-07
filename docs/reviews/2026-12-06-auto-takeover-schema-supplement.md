# Automatic hub takeover: schema supplement (ADR-0086 Amendment E, t-3558)

Date: 2026-12-06. Author: blackview/agent-188. For the maintainer's explicit OK before any `.proto` edit (AGENTS.md: a schema change
needs it). Everything below is additive: no field changes number, type or meaning, and nothing published is edited. Field numbers
were checked free on main at 2c01f84f0, and are reserved here for this step only.

Revised 2026-12-07 after agora-ac's re-read (findings S1 to S3, n1 to n3): the record names the hub's own machine in its takeover
part (`takeover_hub_node_id = 15`, S2); `record_hash` names the takeover part's signed bytes, not the v1 bytes (S1); the candidate
signs its request with its node certificate (S3, two fields on `TakeoverVoteRequest`); and section 2 now states the voter's checks,
the round's nonce and an answer that would not fit (n2, n3), section 3 that the lease never refuses a member's replication connection
(n1). Field numbers re-checked free on main at 2342cd66c.

[ADR-0086 Amendment E](../adr/0086-any-machine-can-be-the-hub-one-authoritative-hub-with-takeover.md) is the decision this supplement
serves. Its `.proto` step waits for the real manual takeover and back (planned right after 0.3.58) and for a free schema slot
(ADR-0161's comes first).

## 1. `schema/agora/v1/devices.proto`

```proto
// ADR-0086 Amendment E: a machine in the owner's list for automatic takeover, in the record's `takeover_members`.
message TakeoverMember {
  // The machine, by its node id. It holds a standby grant in force (Amendment B).
  string node_id = 1;
  // true: it may take over (a candidate, in list order). false: it only votes and counts toward the hub's lease.
  bool candidate = 2;
}
```

`HubRecord` gains four fields (its highest today is `signature = 11`):

```proto
  // ADR-0086 Amendment E: the hub-capable machines other than the hub, in the owner's order. Empty: no automatic takeover.
  repeated TakeoverMember takeover_members = 12;
  // When the owner's permission for automatic takeover ends (ms since the Unix epoch, checked on each machine's own clock). 0 or past:
  // off.
  uint64 auto_takeover_until_ms = 13;
  // ES256, fixed 64 bytes (r || s), by `signer_device_id`, over `agora-hub-record-takeover-v1` (below). Empty: off. `signature` stays
  // over `agora-hub-record-v1`, unchanged, so a machine of an older build follows the record as before.
  bytes takeover_signature = 14;
  // The hub's own machine, by its node id (the node beside the hub that serves this record). Never a member: a machine checks the
  // list against it, since a hub of a later epoch may run on a machine that held a standby grant before. Empty: off.
  string takeover_hub_node_id = 15;
```

**Signed bytes** (`crates/agora-protocol/src/hub_record.rs`, beside `signed_message`, with the same `F(x)` = decimal length, `:`, the
bytes): `agora-hub-record-takeover-v1`, one NUL byte, then:
- `F(signed_message(record))`, the record's v1 signed bytes as one field;
- `F(takeover_hub_node_id)`;
- `F(count of members)`, then `F(node_id) F(candidate as 1 or 0)` for each member in order;
- `F(auto_takeover_until_ms)` as a canonical decimal.

Vectors go in `schema/fixtures/hub-record/takeover-signing-v1.json` beside the v1 vectors.

The takeover part is in force only when all of these hold:
- `takeover_hub_node_id` is not empty;
- `takeover_members` has at least two entries, none repeated, and none is `takeover_hub_node_id`;
- `auto_takeover_until_ms` is in the future;
- `takeover_signature` verifies for `signer_device_id`.

Otherwise the part is off. That is never an error for the record itself, which is followed by its v1 signature as before.

**The record hash** a vote names is SHA-256 (64 lowercase hex) of the takeover part's signed bytes above. Those cover the v1 bytes
too, so two records of one serial that list different members, or end at different times, never share a hash (S1).

## 2. `schema/agora/v1/pairing.proto` (beside `HubAnnouncement`, the UDP 7446 bodies)

```proto
// ADR-0086 Amendment E: the body of an `AGORA-VOTE1` request (docs/specs/pairing.md), sent by a candidate after 90 s without its hub.
message TakeoverVoteRequest {
  // The epoch the candidate follows: the hub that went silent. A vote is for taking over from it, at epoch + 1.
  uint64 epoch = 1;
  // The candidate, by its node id.
  string candidate_node_id = 2;
  // SHA-256 (64 lowercase hex) of the takeover part's signed bytes (`agora-hub-record-takeover-v1`, section 1) of the record whose
  // takeover part the candidate acts on.
  string record_hash = 3;
  // The candidate's node certificate (DER), whose key signs `signature`.
  bytes candidate_cert_der = 4;
  // ES256, fixed 64 bytes (r || s), over `agora-takeover-vote-request-v1` (below).
  bytes signature = 5;
}

// ADR-0086 Amendment E: a member's answer to a `TakeoverVoteRequest`, signed with its node certificate's key.
message TakeoverVote {
  uint64 epoch = 1;
  string candidate_node_id = 2;
  // The machine that answers, by its node id; its certificate is `voter_cert_der`.
  string voter_node_id = 3;
  // true: this machine votes for the candidate at this epoch (once per epoch; the same candidate is answered the same again, but
  // only while this machine still has not heard the hub).
  bool granted = 4;
  // Empty when granted. Otherwise one of: `hub_heard` (this machine heard the hub within 90 s), `other_candidate` (it voted for
  // another one at this epoch), `not_listed` (the candidate is not a candidate of its record), `not_in_force` (its record's takeover
  // part is off or ended), `record_differs` (another record hash), `epoch_differs`.
  string refusal = 5;
  // The request's nonce, echoed (16 bytes).
  bytes nonce = 6;
  // The voter's node certificate (DER), whose key signs `signature`.
  bytes voter_cert_der = 7;
  // ES256, fixed 64 bytes (r || s), over `agora-takeover-vote-v1`.
  bytes signature = 8;
}
```

**The vote's signed bytes**: `agora-takeover-vote-v1`, one NUL byte, then `F(group_id) F(epoch) F(candidate_node_id)
F(voter_node_id) F(granted as 1 or 0) F(refusal) F(nonce as 32 lowercase hex) F(record_hash)`. The group is signed but never sent:
both sides know it.

**The request's signed bytes** (S3): `agora-takeover-vote-request-v1`, one NUL byte, then `F(group_id) F(epoch)
F(candidate_node_id) F(nonce as 32 lowercase hex) F(record_hash)`. A group member that is not the candidate cannot spend the
voters' one vote of an epoch on a candidate that never asked.

**The checks on each side** (n2):
- *The voter* answers only a request whose certificate chains to the group's hub CA of its kept record, names `candidate_node_id`
  as its subject, carries the serial and key hash its copy holds for that machine (`devices`, not revoked), and whose signature
  verifies. Anything else gets no answer at all, as a wrong tag does. Then the rules of Amendment E decide `granted` or the refusal.
- *The candidate* counts an answer only when it echoes the nonce of a request of its current round, sent to that member's
  addresses; its certificate passes the same checks for `voter_node_id`, a listed member; its signature verifies; and `epoch`,
  `candidate_node_id` and `record_hash` are its own. One answer counts per member. A new round has new nonces, and an answer to an
  earlier round is never counted.

**Datagrams** (`docs/specs/pairing.md`, a section beside `AGORA-FIND1`):
- **The request** is 1200 bytes, zero-padded. In order:
  - the 11 bytes `AGORA-VOTE1`;
  - a 16-byte random nonce;
  - a 32-byte tag, HMAC-SHA256 under the group key over `AGORA-VOTE1 || nonce || length || body`;
  - a 2-byte big-endian body length;
  - the `TakeoverVoteRequest` body.
- **The answer** is the 12 bytes `AGORA-VOTE1A`, a 2-byte length and the `TakeoverVote` body. It is never larger than the request,
  and goes only to the request's source. An answer that would not fit in 1200 bytes is not sent (n3): the voter keeps its vote, and
  the candidate counts that member as not answering. A node certificate is well under 600 bytes, so this is a guard, not a case.
- Rate limits are shared with FIND. A nonce is answered once (the last 4096). A wrong tag gets nothing.

## 3. Error code, audit, capability

- **`hub.lease_lapsed`** (no parameters): `crates/agora-protocol` `ErrorCode::HubLeaseLapsed`, a row in `docs/specs/error-codes.md`
  and a line in `locales/{en,tr}/errors.ftl`. With it the hub refuses windows and machines while it lacks its majority. It never
  refuses a listed member's replication connection, which is how it hears the members again and regains its lease (n1).
- **Audit actions** (not schema; listed for review): `hub.lease_lapsed[heard=K,of=N]`, `hub.lease_regained`, and
  `hub.takeover_auto[epoch=N]` with the voters' node ids in the outcome.
- **Capability `hub.auto_takeover.v1`**: stated by a node (its machine answers votes), by a standby (it watches and asks), and by a hub
  (it keeps the lease and accepts a record draft with a list). A hub refuses a draft that lists a machine whose last `Hello` did not
  state it.

## 4. What the window and the record draft carry

`HubRecordDraft` (the hub's draft for the owner's window, step 2) needs no new field: the window adds the list and the end to the
record it signs, and makes the second signature with the same device. The record's checks (`check`, `check_follow`,
`check_takeover`) are unchanged for the v1 part. A new `takeover_part_in_force(record, now)` is used only by the lease, the candidate
and the voter.

## 5. Step order once OK'd

1. The schema: protos, golden fixtures for `HubRecord` with the four fields, `TakeoverMember`, `TakeoverVoteRequest` and
   `TakeoverVote`, the signing vectors (the record's takeover part, the request, the vote), `ErrorCode::HubLeaseLapsed`,
   `scripts/check-schema.sh`, `npm run gen` and the web suite.
2. Then the plan's S3 to S8.
