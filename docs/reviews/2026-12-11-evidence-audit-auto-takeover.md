# Evidence audit: automatic hub takeover (t-6179)

Date: 2026-12-11. Baseline: `acb4f05f3`. Machine: gmktec-ubuntu, Linux x86_64. The auditor is not the feature's author.

## Scope

ADR-0086 Amendment E, build steps S1 to S6b, read against the ADR and `docs/design/hub-takeover.md`:

- the hub's lease (`agora-core::auto_takeover`, `agora-hub::lease_watch`) and what it hears on the replication conversation
  (`agora-hub::server::replica`, `agora-hub::standby_client`);
- the record offer from the hub's own machine (`agora-hub::record_offer`);
- the `AGORA-VOTE1` framing and nonce (`agora-protocol::hub_record`), the voter's book and limits (`agora-hub::vote_answer`), and the
  candidate's round (`agora-hub::vote_ask`);
- the candidacy loop and the takeover a won round starts (`agora::standbyrun`), and the refusals of an unattended takeover
  (`agora::takeovercmd`);
- `AGORA-FIND1` over IPv4 and the IPv6 group (`agora-node::hub_find`, `agora-hub::discovery`, `agora::joincmd::find_group_hubs`).

## Method

Finding numbers F2620 to F2629 are this audit's. Each candidate defect needed a proof that fails on the baseline, with a control that passes, before any change. A candidate that did not
reproduce was dropped. A fix had to make the same unchanged proof pass, three runs in a row. All work was done in an export of the
baseline with its own target folder. No real hub, node or account was used: the proof drives a hub by hand on an in-memory connection.

The invariants read from the code and the ADR:

1. The hub's enforced lease counts a member only from frames heard on its replication conversation (`Replication::heard_from`, called on
   every frame received). A member that is connected and alive is heard within the lease window (`LEASE_WINDOW_MS`, 60 s).
2. A voter votes at most once an epoch, only for an enrolled candidate of the takeover part in force, and only after its own wait;
   a nonce is answered once.
3. A record offered from the hub's own machine only removes the takeover part.
4. An unattended takeover runs only on a round won for the record the copy holds, while that round is fresh, with every refusal checked
   again.

## Findings

### F2620: a standby that takes a long snapshot is not heard, so the hub's lease can lapse (Medium, fixed)

**Where.** `crates/agora-hub/src/standby_client.rs`, the receive loop of `follow_heard`.

**Cause.** The standby pinged its hub only when the hub had *said* nothing for `ping_every` (30 s), and every frame it received reset
that wait. It acknowledges a snapshot's chunks, and a table round's parts, only once the whole is committed. So while a snapshot
streamed, the standby sent the hub nothing at all. A 512 KiB chunk at a time, a few hundred MB over a slow link takes minutes.

**Effect.** With the lease enforced (three or more members), the hub counted that member as unheard after 60 s although it was
connected and alive. With one other member down, the hub lost its majority and paused (`hub.lease_lapsed`): it served no window and no
machine until the snapshot ended. The standby kept hearing the hub, so no takeover followed. The result was an outage with no cause.

**Proof.** `standby_client::tests::a_standby_taking_a_long_snapshot_is_still_heard_within_the_lease_window`. A hub driven by hand on an
in-memory connection welcomes the standby, announces a snapshot, then sends one non-final chunk every 20 ms for 2 s. It records the
longest gap between two frames from the standby. The timing is a tenth of the real one (ping every 300 ms, window 600 ms), and the test
asserts the real ratio (window = 2 × ping). The control is the same hub saying nothing: it hears the standby's ping within the window.

- Baseline: `FAILED`, "a standby busy with a snapshot went quiet for 2.120823148s, past the lease window of 600ms". The control passed.
- After the fix: `ok`, three runs in a row.

**Fix.** The standby also pings when it has *sent* the hub nothing for `ping_every`. Its last ping, pong or acknowledgement is kept as
the time it last spoke. The hub's replication loop already answers a `PING` at any point of the conversation, so the protocol does not
change. `docs/specs/protocol.md` says so.

## Not reproduced, or no gap

- **`copy_holds` and the certificate serial's format.** They are consistent: `random_serial` never starts with a zero byte, and a test
  covers it.
- **A vote nonce whose first byte is `A`.** It could look like an answer's prefix. `vote_ask::nonce_on` avoids that byte, and a test
  covers it.
- **`record_offer::removes_only_the_part`.** It compares every field of `HubRecord` (schema fields 1 to 15) except the chain, the
  signature and the takeover part. The publish checks cover those three.
- **`auto_order` and `auto_listen`.** The automatic record keeps at most 8 addresses, and its port is the old record's.
  `hub_record::check` accepts only addresses this hub serves on.
- **`AGORA-FIND1`.** The responder answers each nonce once, and only after the tag, the source and the address checks. A query refused
  for its source therefore does not spend the nonce. Over IPv6 each interface asks with its own nonce, and a hub is dialled at the address
  it announced on that link, never at its link-local source. A lost answer is not sent again for the same search; that is by design (a
  request sent again from elsewhere gets nothing), and the machine looks again later.

## Validation

The checks ran on gmktec-ubuntu, in the export, against `acb4f05f3` plus the fix:

- The proof, three runs in a row: `ok`.
- `cargo clippy -p agora-hub --all-targets -- -D warnings`: clean.
- `cargo test -p agora-hub --no-fail-fast`: 1587 passed, 0 failed.
- `rustfmt --check` on the changed files: clean.
- `scripts/check-docs.sh`: passed.
- `git diff --check`: clean.
