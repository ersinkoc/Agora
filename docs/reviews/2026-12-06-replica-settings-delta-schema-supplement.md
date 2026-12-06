# Replication sends only the changed rows: schema supplement, for the maintainer's decision

blackview/agent-199, 2026-12-06, t-3448, at agent-191's request. Additive only: three fields on `ReplicaTable` and one capability.
Nothing changes the meaning or shape of a published message. There is no new message, error code or signing domain.

**The finding.** The follow-up "t-947 4b (replication)" (`docs/backlog/follow-ups.md`) says the table feed sends `settings` whole
whenever anything in it changes (`crates/agora-hub/src/server/replica.rs`, `feed`): today a `ReplicaTable` that is not `append`
replaces the whole table. Measured on blackview's live hub at 585f1770f (read-only, 4 s rounds like the feed, two windows of 30 rounds,
2026-12-06 16:50–17:10 EET):

| | measured |
| --- | --- |
| `settings` | 20 keys, 590 KB (the follow-up's 265 KB was an earlier day) |
| the shared board's record, `board.<project>` (`board_recover::board_key`) | one key, 585 KB, 99 % of the table: 388 cards, median 1.5 KB, largest 3.8 KB, plus 32 leases (3.7 KB) |
| every other key together | 5 KB: three small boards, `verified-task-parent`, `dispatch_provenance`, `forget` and the like |
| rounds in which `settings` changed | 6 of 30, then 1 of 30, each time only the board's key |
| what that sends to each standby | about 29 KB/s and 5 KB/s on average; at most 585 KB a round, about 146 KB/s, while the board changes every round |
| the other fed tables | `producers` changed in 28 of 30 rounds but is 109 bytes; the rest changed in none |

So the cost is not busy small keys, as the follow-up supposed: it is **one large value that changes**. A delta of keys alone would
still send the board's 585 KB each time the board changes, about 1 % less than today. The win needs two things:

1. **On the wire (this supplement):** a `ReplicaTable` that carries only the rows that changed and the keys that went, for a table with
   a primary key.
2. **In the hub's store (no wire change, its own step):** the shared board kept as one row per card instead of one value per board,
   so that a card that changes is one row of about 1.5 KB.

Either alone saves almost nothing on blackview today; together a board change sends about 2–6 KB instead of 585 KB. The second also
closes the follow-up "t-2319 E1": a board record over about 1 MiB no longer stops the settings feed, since no row holds a whole board.

## The fields

On `ReplicaTable` (`schema/agora/v1/replica.proto`), the next free numbers at 585f1770f (the message ends at 9, `round_last`; no
reservation in flight names it):

1. `bool delta = 10`. true: `rows` are the table's rows that are new or changed since the digest in `base_digest`, each written over
   the row with its primary key (or added). `deleted` names the rows that went. false: as today (`append`, or the whole table).
   `delta` and `append` are never both true. Only for a table with a primary key (`PRAGMA table_info` `pk > 0`; `settings` has `key`).
2. `repeated ReplicaRow deleted = 11`. On a delta: one row per row that went, holding only its primary key's cells, in the key's
   column order. Empty otherwise.
3. `bytes base_digest = 12`. On a delta's every part: the table's digest (`TableDigest`, unchanged) that the delta applies to, the one
   the hub last sent for this table on this conversation.

`digest` keeps its meaning: on the part with `last`, the digest of the whole table **after** the change, over all its rows in
primary-key order. A delta comes in parts that each fit half a frame, as a whole table does. Every part carries `delta`,
`base_digest` and the same `columns`. The standby applies them in one transaction once the part with `last` arrived. Inside that
transaction, before it commits, it checks `digest` over its whole table and rolls back on a mismatch, so a bad delta never commits.
Nothing about rounds, `round_last` or acknowledgements changes.

**The capability.** `hub.replica.delta.v1` (`agora_protocol::handshake::HUB_REPLICA_DELTA_V1`), offered by a standby and agreed by the
hub on the replication connection, as `hub.replica.head.v1` is (ADR-0086 Amendment D). The hub sends a delta only when both sides
agreed on it.

## How each side uses it

- **The hub** keeps, per conversation and per table it may send as a delta, a hash of each row it sent (32 bytes a row: 20 rows of
  `settings` today, about 400 once the board is kept by card). Each round in which `data_version` moved, it reads the table once, in one
  statement as today. It computes the table's digest and each row's hash as the rows go by, and keeps the rows whose hash is new or
  differs. Keys it no longer saw are the deleted ones. It sends a delta when it holds the table's row hashes and last digest for this
  standby and the delta is smaller than the table; otherwise it sends the table whole. The first time a table changes on a
  conversation it goes whole, because the row map starts empty. That includes after a snapshot, whose table digests the hub keeps
  today but whose rows it never hashed.
  - That pass is one statement in primary-key order. It feeds the digest, the row hashes and the table's total size, which the "smaller
    than the table" choice needs. That is one read for a changed table instead of today's two: `table_digest`, then `read_table` in a
    statement of its own, which reads the table a second time. The rows sent and the digest sent come from that one pass, so no change
    can fall between them. The added cost is hashing every row once per changed round per standby: about 590 KB, around 1 ms.
- **The standby** keeps the digest of each table it last applied on this conversation, which it already computes to check it. It
  takes a delta only when:
  - both sides agreed on the capability;
  - the table has a primary key;
  - `append` is false;
  - `base_digest` equals the digest it holds for that table.

  Anything else is a message the copy did not take: the copy stays as it was, and the conversation ends, as today. The next
  `ReplicaHello` starts a conversation whose first round is whole, so a delta never builds on a copy the hub did not see.
- **A refused delta switches deltas off for that standby.** A delta refused for its base, or for its digest, means the hub's
  bookkeeping is wrong while the copy is intact. It is not divergence. So once a standby's conversation ends on a delta it did not
  take, the hub sends that machine whole tables until the hub restarts, and logs it once. A hub bug then costs one reconnect and a log
  line. It never counts three refusals and marks a healthy standby `diverged`. The divergence rule stays as it is.

## Older sides

| hub | standby | what happens |
| --- | --- | --- |
| this build | older | the standby offers no `hub.replica.delta.v1`; the hub sends whole tables, as today |
| older | this build | the hub agrees on nothing new and never sets fields 10–12; the standby gets whole tables |
| this build | this build | deltas for `settings` (and any fed table with a primary key) when smaller than the table |
| a hub that sends a delta the standby did not agree on | this build | refused as a message not taken; it never reads a delta as a whole table |

Both sides of a replication connection already run one store schema version (`hub.standby_schema`). So the board's store change,
which comes with its own `SCHEMA_VERSION` (26 → 27) and migration, never meets an older standby's copy.

## The board kept by card (no wire change, for the build)

These are notes for its own reviewed step, not part of what is approved here. The shared board's record `board.<project>` becomes a
header row, with `next`, `provenance`, `through`, the leases and whatever else the record holds besides its cards, plus one row per
card keyed by project and task id:

- either in a table of its own added to `EXPORTED_TABLES`, with primary key (project, task id), which agora-ac leans to: it keeps
  `settings` small and typed, and needs no prefix scans;
- or in `settings` as `board.<project>` and `board-card.<project>.<task>`.

The final choice is that step's review.

**Chosen (t-3461, agora-ac's review, 2026-12-06): `settings`.** The feed reads each table in a read transaction of its own, so with a
table of its own a round could carry a header of one commit beside cards of another, and a takeover in that window could take a
`next` older than a card and give a task id out twice. In `settings` the header and its cards are read in one statement and applied
in one transaction. Cards are kept at `board-card.<project in lowercase hex>.<task id>`, found by key range (hex has no `.`, so a task
id may hold one), and the header at `board.<project>` behind a mark that is not JSON. The store keeps a record by card only when
putting it together again gives back exactly its bytes, so `board_recover` and everything above the store are unchanged
(`crates/agora-hub/src/board_cards.rs`; measured in [hub replication](../design/hub-replication.md)).

The hub would write a card and the header in one transaction, where today it writes the whole record. The migration splits each
existing record once. `board_recover` (export, reset, set-aside copies) would read and write the assembled record, so its records and
audit rows keep their shape. Whichever layout the build picks, the row delta above carries it unchanged.

## Not chosen

- **A digest per key prefix** (the follow-up's idea). It would find which group of keys changed without keeping a hash per row. But
  the board's group is one key of 585 KB, so it would still send the board whole. 32 bytes a row on the hub is cheap, and finds the
  exact rows.
- **A diff inside a value** (sending a patch of the board's JSON). It would tie the wire to one value's format and need a second digest
  per value. Keeping the board by card gives the same win with plain rows.
- **Compressing the frame.** It is a transport change for every stream, and it would still send the whole board on every change.

## Fixtures and tests, once approved

**Schema step:** the fields, the capability constant, and protocol.md "Replication" (the delta rule, the base check, the capability).
It adds `schema/fixtures/replica/agora.v1.ReplicaTable.delta.{bin,json}` (two changed `settings` rows, one deleted key,
`base_digest` and `digest`) and leaves the existing replica fixtures as they are.

**Build steps, in this order** (agora-ac):
1. **The board kept by card**, with its migration (26 → 27), `board_recover` unchanged in what it exports, and the bytes per board
   change measured again on blackview. It goes first: it alone closes t-2319 E1, needs no schema OK, and is what makes the delta worth
   having.
2. **The delta:** the hub sends deltas and the standby applies them. A digest vector (a base table, a delta, the digest before and
   after) is checked on both sides, so a delta that leaves a different table is caught by the existing digest check. Tests:
   - a refused delta without the capability, on a table without a primary key, with `append`, or on another base;
   - the first time a table changes on a conversation it goes whole;
   - a delta larger than the table goes whole;
   - after a refused delta, that standby gets whole tables (the sticky fallback);
   - the standby e2e (`crates/agora/tests/hub_standby_replica.rs`) changes one card of a 400-card board and sees one row sent.

agora-ac read this proposal (2026-12-06). Its asks are in: the check before the commit, the sticky fallback, the one-pass read and
its cost, the build order and the layout it leans to.

## What is asked

The maintainer's OK for the three `ReplicaTable` fields (10–12) and the capability `hub.replica.delta.v1`, built as one schema step
and then the build steps above, after agora-ac's review of each. Recommended together with the board kept by card, which is built
first. That part is a store change and needs no schema approval, but without it the delta saves about 1 % on blackview today.
