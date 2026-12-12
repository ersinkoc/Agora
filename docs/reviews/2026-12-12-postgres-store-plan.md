# A Postgres store for team mode (M2.4, ADR-0049 T3): a plan

Date: 2026-12-12. Written by agent-225 for agent-224 (plan only: no code, no dependency, no schema). The facts below were read from
`main` at 995bd5134.

## What ADR-0049 says, and what is built

ADR-0049 decision 1 puts a Postgres `EventStore` third (T3), "only when a measured need appears (many users, hub high availability),
behind the trait that exists". T1 (users and roles) and T2 (the audit trail) are built, and so are per-user devices and members' access
to shared boards (M2.4). Since ADR-0049 was written, hub high availability came by another road: ADR-0086's standby copy and takeover
(t-947, t-3558: a standby machine keeps a copy of the hub and can take over, by hand or automatically).

## What the hub's storage is today

- **One SQLite file** (`hub.db`, `rusqlite` 0.43 with `bundled`), `SCHEMA_VERSION` 28 with its migrations in `store.rs`, 43 tables
  and 20 triggers there (plus 2 in `audit_chain.rs`), WAL with `synchronous=NORMAL`. Its own checkpoint thread (t-5140) keeps the
  WAL from stalling the hub's lock.
- **The trait is thin.** `EventStore` has 8 methods: append (plain, resync, resent), `acked`, `events_after`, `setting`,
  `set_setting`. `Hub` holds `Arc<SqliteStore>`, not `dyn EventStore`. 29 modules outside `store.rs` reach SQLite directly (the
  store's `lock()` gives a `Connection`; about 270 sites): boards and cards, audit and its chain, devices, users, passkeys, sign-in,
  enrollment, shares, plugins, the clipboard, dispatch references, the standby grant, replication's readers.
- **SQLite-specific SQL** in non-test code: about 50 `PRAGMA`s, 20 `ON CONFLICT` and 7 `INSERT OR`, 11 `json_` calls, 19 uses of
  `rowid`, 8 `AUTOINCREMENT`, triggers that keep the audit append-only and chained, `user_version` as the schema number, online
  backup for exports, and separate read-only connections (`open_reader`) for replication's long reads.
- **Replication is logical, not file shipping.** ADR-0086's feed sends events at the hub's positions, exported tables with digests,
  the audit tails and, when needed, a snapshot. The standby's `standby.db` is the hub's own schema, so a takeover opens it as a hub.
- **The load is small.** Measured on blackview's live hub (docs/design/hub-replication.md, 2026-12-03): 46 MB after 21.5 days,
  14,784 events in the last 24 h, a peak of 30 events in one second. The store applies 12,000 events a second (one transaction each),
  and the ingest test (`tests/ingest_measure.rs`) has an append's median at about 30 µs.

## Does Postgres fit beside replication and takeover, or replace them?

For a deployment that runs on Postgres it would **replace** them. Postgres brings its own replication (streaming, a managed
service's failover), and running ADR-0086's feed on top of it would keep two copies that can disagree. The hub's single-writer model
stays: one hub process owns the in-memory view and the board locks. A second hub process may only stand by, and it takes over by
holding a Postgres advisory lock (or a lease row) in place of ADR-0086's hub record and epoch. So a Postgres hub is a second
deployment shape, not a second backend under the same features:

| | SQLite hub (today) | Postgres hub |
|---|---|---|
| Durability | WAL + checkpoint thread | the server's |
| High availability | ADR-0086 standby and takeover | the database's replication; a standby hub process takes the lock |
| Backup and restore | `agora hub export` (online backup) | the database's tools; `agora hub export` would write the same JSON/record form |
| Hot path | in-process, ~30 µs an append | a round trip per transaction (loopback ~0.2–0.5 ms, more over a network), under the hub's lock |

The last row matters most. The hub appends an event under its lock, so every append's round trip holds every window and machine
waiting on that lock (ADR-0022's budgets, `ingest_measure`). A Postgres hub would need appends batched or moved off the lock first,
and that is a hot-path change needing its own measurement.

## What a `Store` seam would take

1. **Narrow the direct SQL.** Move each of the 29 modules' SQL behind the store, as typed methods grouped by area (boards, audit,
   identity, sharing, plugins, replication). This is mechanical but large: about 270 sites, each with a test already. It is worth doing
   only if a second backend is really coming. On its own it gains little: the code moves, but the behaviour stays the same.
2. **Make `Hub` generic or `dyn`.** `Arc<dyn Store>` costs a virtual call per append, which is noise against SQLite's 30 µs. A
   generic `Hub<S: Store>` spreads into every module and test.
3. **Translate the SQLite-specific parts.** `ON CONFLICT` and `INSERT OR` map to `ON CONFLICT ... DO`. `rowid` and `AUTOINCREMENT`
   become `BIGSERIAL` or `IDENTITY`, and the event position must stay gap-free, which Postgres sequences are not across rolled-back
   transactions, so it would come from a counter row under the lock. JSON becomes `jsonb`. The audit triggers become plpgsql (the chain's
   hashes must come out identical). `user_version` becomes a migrations table. Online backup is left to the database.
4. **Two migration histories.** SQLite's 28 steps stay. Postgres starts at a baseline that equals version 28 and then has to follow
   every later change in both, so every schema change after it costs twice and needs a check that the two agree (a dump compared
   table by table).

## Dependency cost (each needs a line of justification)

- `postgres` (synchronous, matching the hub's synchronous store calls) or `tokio-postgres` (the hub runs on tokio). Either pulls
  `postgres-protocol`, `postgres-types`, `fallible-iterator`, `bytes` and more: about 20 crates.
- TLS to a remote server: `tokio-postgres-rustls` (the hub already uses `rustls`).
- A pool (`deadpool-postgres` or `r2d2_postgres`), unless the single-writer hub keeps one connection plus one for readers.
- All of it behind a Cargo feature (`postgres`), off by default, so the single binary and its size budget stay as they are for
  everyone else.

## What is ADR-level

- **A new ADR**, or ADR-0049 Amendment A, for the deployment shape: a Postgres hub replaces ADR-0086's replication and takeover with
  the database's own, takes over through an advisory lock, and supports `agora hub export` / import across the two backends. It also
  covers what a Postgres hub does not offer (a machine's standby copy) and how an owner moves from SQLite to Postgres (an import of
  the export).
- **The dependency policy:** a new optional dependency tree behind a feature.
- **ADR-0022:** the hot path's budget for a networked append, and the move of appends off the hub's lock (or their batching).
- **No protocol schema change** is needed: the wire stays the same, and only the store changes.

## Recommendation

**Do not build it now; record the measurement that would trigger it.** The need ADR-0049 named has not appeared. The hub's load is
four orders of magnitude under what SQLite applies (a peak of 30 events/s against 12,000). The many-users case is a handful of
people on one hub, and high availability is built (ADR-0086). Building the seam now would move about 270 SQL sites, double every
future schema change and add about 20 crates, for a deployment nobody runs.

Instead:
1. **Write the trigger into ADR-0049** (Amendment C, Proposed, written with this plan): T3 starts when a real hub shows one of these: sustained ingest
   above 1,000 events/s, `hub.db` above 10 GB, more than 50 people, or an owner who must keep the hub's data in an existing Postgres
   (a compliance need). The hub's metrics (ADR-0136) already show the first two.
2. **Keep the seam from getting worse at no cost.** New hub modules take their SQL through store methods, not `lock()`. This is a
   line in the hub's contributor notes, with no refactor.
3. **Mark M2.4's Postgres point "deferred on measurement"** in the roadmap, leaving M2.4 open for the two-person LAN run only.

## If the maintainer wants it built anyway: small steps

Each step ships alone, and a SQLite hub is unchanged after every one.

1. ADR (the deployment shape above), and the measurement of an append over loopback Postgres under the hub's lock (a throwaway
   bench, recorded, not merged).
2. The seam, one area per commit (identity, audit, boards, sharing, plugins, replication), each green on SQLite alone.
3. `Hub` over `Arc<dyn Store>`, the append path batched or off the lock as step 1's numbers require (ADR-0022 benchmark in the
   commit).
4. The Postgres backend behind `--features postgres`: the baseline schema equal to SQLite's 28, the audit chain's triggers, the
   advisory-lock takeover, export and import across backends.
5. A cross-backend check: the same scripted run on both, with the exports compared table by table.

**CI without a real server:** the default build and tests never need Postgres. The `postgres` feature's tests are `#[ignore]` unless
`AGORA_TEST_POSTGRES_URL` is set. They run in a container: locally on blackview through Docker (as the visual regression does, one
`postgres:17` container per run on a random port, removed after), and in `ci.yml` as a `services: postgres` job when CI is started by
hand. No mock server: a fake would test the translation against itself.
