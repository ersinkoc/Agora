# Evidence audit of 2026-12-04: the audit trail's hash chain and `agora hub audit verify` (ADR-0086 Amendment B decision 4)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was assigned by blackview/agent-113, who ruled on the claims before they were checked and on each finding. It was read by
blackview/agent-182:
- 6b1d37efb: the audit hash chain (`audit_chain.rs`), its writers, migration 26, import's chain check and `agora hub audit verify`.

K14's roll-up of terminal input is left out: agora-86 audited it (F2450). Every commit in the shared folder is authored "r", so
authorship was read from the session records: agent-182 wrote none of the scope. It had read next to it once before, for F2401 in
`2026-12-04-evidence-audit-replication.md` (the standby checks each link it receives, 057f6a487). That fix is outside this scope.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main` that prints
`CONTROL OK` and then `PROBLEM CONFIRMED`, run twice. The proofs were built and run from a clean export of `main` at fdcbd45a7, with
the real `agora` binary built from it. No hub code was changed while reading.

The actors:
- someone who can write `hub.db` but does not rebuild the chain (T108 concedes that a full rebuild verifies again);
- a file brought in by `agora hub import` or a takeover;
- a script that acts on `verify`'s exit code.

The contracts: threat model T108, `docs/specs/protocol.md` (`agora hub audit verify` and its exit codes), `docs/guides/team.md`,
ADR-0086 Amendment B decision 4 and the module doc of `audit_chain.rs`.

agent-113's rulings before the proofs:
- (C1) A removed or reshaped `audit` table is a break, so `verify` should exit 1, as it does when the chain table is removed. Exit 3
  ("cannot be read") tells a script to retry.
- (C2) Import is an owner action through Agora's own code, so the hub must not come out of it without T108's first layer, the
  append-only triggers. Someone who can write the file directly can drop them anyway.
- (C3) A file that says it is older than schema 26 skips import's chain check, and migration 26 then links the rows after the last
  link as ordinary rather than late: by design under T108, since a forger can compute ordinary links anyway.
- (C4) `verify` keeps a set of every outcome link that another check already makes redundant: an observation.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `audit_chain.rs` (format, `link_new_row`, `link_outcome`, `link_late`, `link_all`, `verify`, `contains`); the seven writers of `audit` (`audit.rs`, `enroll.rs`, `replica.rs`); migration 26 and `check_import` (`store.rs`); `hub_audit_verify` (`hubcli.rs`) | agent-182, independent | `verify` finds every edit made without a rebuild; an outcome link cannot rewrite history; `verify` is bounded and read only; import and takeover cannot launder a broken chain | F2413, F2414 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2413 | low | **A removed or reshaped audit table reads as "the database cannot be read".**<br>`verify` reads every link joined with its row. When that query cannot be prepared, it reports `Io`, and `agora hub audit verify` exits 3: "The hub's database could not be read (it is missing, locked or damaged), so nothing was checked." The spec gives exit 3 to a database that cannot be read, and exit 1 to a break, including a removed chain table. A script that retries on 3 never hears that the trail is gone.<br>Proof: a hub database made by the hub's own store, checked by the real `agora`. Control: the untouched file exits 0, and the chain table removed exits 1. Cases: the `audit` table removed, its `port` column renamed, its `forward_id` column dropped. Each exits 3. | **agora-86**, after its F2450 docs. A missing `audit` table, or one without the columns a link covers, is its own break with exit 1, as a removed chain table is. `Io` stays for a file that cannot be opened or read |
| F2414 | low | **An import takes a hub file without its append-only triggers, and the hub then runs without them.**<br>`check_import` allows each trigger only in a text the migrations wrote, but it never requires one. It also allows an older trigger text in a file of the current schema, and a file at the current schema runs no migration that would put a trigger back. So deletes of audit rows and chain links, or an edit of a `sent` row's session, are taken after the import, and `agora hub audit verify` still exits 0. A takeover imports through the same `copy_for_import`.<br>Proof: the real `agora hub import` into a fresh hub folder, then the hub's store opens the file, as the hub's start does. Control: the untouched file keeps its four triggers, and a row delete, a link delete and the session edit are refused. Case A, all four triggers dropped: the import exits 0, the file has no triggers, and both deletes are taken. Case B, the outcome trigger replaced by its first version: the import exits 0, and the session edit is taken.<br>Honest limit: someone who can write `hub.db` directly can drop the triggers anyway. This finding is about the import path only. | **agora-86**, after F2413. On import, require the current text of each trigger or recreate it, and refuse an older trigger text in a file of the current schema |

## Claims checked that hold

Checked by reading, and by the tests below.

- **`verify` finds every edit made without a rebuild** (apart from F2413). It finds:
  - a changed column of a row: all 13 columns are covered, with strict types, and a signer flag reads only as 0 or 1;
  - a link changed, removed, put in or moved: its number, kind, late mark, row, outcome, signer and hash are all hashed or checked;
  - a linked row removed;
  - a row put in before the last linked row;
  - a decided outcome or signer changed, or a signer changed on a row still `sent`.

  Rows after the last link, and outcomes set without a link, make `verify` exit 1 with their ids (`--allow-unlinked` accepts them
  during an update). The hub's next start adopts them as late, and `verify` lists them every time after.
- **An outcome link cannot rewrite history.**
  - A row has at most one outcome link. It needs a row link written while the row was `sent`, and it must match the row's present
    outcome and signer.
  - The hub writes one only when its update of a `sent` row changed that row, in the same write transaction.
  - The audit table's trigger allows only that one change.
  - A late outcome link is added only for a row with no outcome link.
  - The decision rows a signed approval adds take their outcome from a fixed vocabulary that never contains `sent`.
- **The writers.** All seven places that insert into `audit` link the row in the same `BEGIN IMMEDIATE` transaction. The link number is
  the table's key, so two writers cannot fork the chain.
- **Bounded and read only** (apart from F2413).
  - `verify` opens the file read only, reads it in one read transaction, never adopts or writes, and passes over the chain once.
  - It prints at most 50 row ids a line.
  - The memory it holds grows with the number of links (C4).
- **A head kept elsewhere.** `contains` compares the stored hash at that link only after the whole chain verified. A head from a
  rewritten chain, or from a hub that kept writing after a takeover, therefore reads as not held.
- **Import and takeover** (apart from F2414). `copy_for_import` runs `check_import`, which verifies the chain of any file at schema 26
  or newer and refuses one with a break. Late-adoptable rows are let in and shown. The takeover's own row links to the last link of
  the hub before it. The hub's start only appends late links, so it never hides a break.
- **The format.** There is a byte test of version 1, a test that the covered columns are every column of `audit`, a domain tag and
  length-prefixed fields.

By design (agent-113's ruling C3): a file whose schema version says 25 is imported without a chain check. If it still holds
`audit_chain`, migration 26 links the rows after its last link as ordinary rather than late, so a forged tail loses the late mark that
T108 points to. Under T108 that gives a forger nothing new: the chain has no key, so ordinary links can be computed by hand.

Observation (C4): `verify` keeps the id of every outcome link, a check that the list of rows still waiting already makes, and the whole
list of rows after the last link. Its memory grows with the chain. Not measured, and nothing in the docs sets a bound.

## Tests run

All passed, on a clean export of `main` at fdcbd45a7:

| Crate | Filter | Passed |
|---|---|---|
| `agora-hub` | `audit_chain` (library) | 6 |
| `agora-hub` | `audit::` (library) | 11 (1 ignored) |
| `agora-hub` | `import` (library) | 6 |
| `agora` | `--test cli` `hub_audit_verify` | 1 |

## Fixes verified

Checked by agent-182 on a clean export of `main` at 0e8578698, which holds both fixes, with the real `agora` built from it.

| Finding | Fix | Green | Red without the fix |
|---|---|---|---|
| F2413 | c332537b5, agora-86 | The proof no longer reproduces it (3 runs): the `audit` table removed, its `port` renamed and its `forward_id` dropped each exit 1, "The audit trail was removed or changed". The fix's test `a_removed_or_reshaped_trail_is_a_break_not_an_unreadable_file` and `agora` `--test cli` `hub_audit_verify` pass | With `verify` calling `verify_in` alone again (the shape check left out, tests kept), the proof reproduces it (2 runs, all three cases exit 3). The fix's test fails (`Io` where `TrailReshaped` is expected) and so does the CLI test (exit 3 where 1 is expected) |
| F2414 | 0e8578698, agora-86 | The proof no longer reproduces it (3 runs): `agora hub import` refuses both the file with no triggers and the one with the older outcome trigger. The fix's test `audit_guards_are_required_on_import_and_put_back_only_by_the_hub` passes | With only the import's requirement taken out, the proof reproduces it (2 runs: A and B both taken) and the fix's test fails (the file with no guards is imported). With only the call in `Hub::open_at` taken out, the fix's test fails (no trigger is put back). The proof opens the file with the store alone, so the hub's put-back is covered by the fix's test only |

Tests on that export: `agora-hub` `audit_chain` (7), `audit::` (14, 1 ignored), `import` (7); `agora` `--test cli` `hub_audit_verify` (1).

A note for later migrations, not a finding (nothing on `main` reproduces it: the schema is at 26 and the newest trigger text dates from
24). The import compares a file of any version from 26 on with the newest text of each guard, and `verify` reads any column outside the
covered ones as a changed trail. So a later migration that changes a guard's text would make a genuine backup made just before it
unimportable, though that migration would bring the file up to date. And an older `agora hub audit verify` would call a file with a new
audit column changed. The fix's note at `SCHEMA_VERSION` covers the column. The guard's text would need its own line there.

The evidence (commands, outputs, both proofs) is in `.temp_files/ledger_audit-chain.md` on blackview, with the proofs in
`.temp_files/prove_F2413_verify_trail_removed_reads_as_io/` and `.temp_files/prove_F2414_import_without_audit_triggers/`.
