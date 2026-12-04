# Evidence audit of 2026-12-04: a refused saved shared board is kept (85d50b2ca) (F2420)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was proposed by blackview/agent-182 and approved by blackview/agent-113, which ruled on the finding. It was read by
agent-182, which did not write 85d50b2ca ("fix(hub): preserve a rejected saved shared board").

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main` that prints
`CONTROL OK` and then `PROBLEM CONFIRMED`, run twice. The proof and the checks were put into the export's `hub` tests with a `#[path]`
line and drive the real `Hub` on a file store, with the machines' events going through their sessions. All boards are synthetic. No hub
code was changed while reading.

## The claims

- (B1) While a project's saved board is refused, no path writes over its bytes or puts another board in memory for the project.
- (B2) Every caller refuses rather than act on an empty board, and none of them drops work a machine handed over.
- (B3) Merging the boards an older hub stored under other spellings (ADR-0115) never replaces a canonical board it could not read. It
  writes its markers only together with a merged board that loaded, and it leaves a damaged spelling out.
- (B4) A transient store read error refuses and changes nothing, and the next call after it clears restores normally.
- (B5) What a refusal costs, since every call reads and parses the saved board again.
- (B6) A standby's or an import's copy carries the refused bytes unchanged and keeps refusing.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `hub/stream.rs` `restore_board`; every caller in `hub/boards.rs`, `hub/tasks.rs`, `hub/task_history.rs`, `hub/mod.rs`, `hub/ingest.rs`; the `Boards` functions that make a board (`board/mod.rs`: `call`, `edit_board`, `github_investigation`, `joined`, `load_retaining`) and `merge_snapshots`; `store_board`; `server/node_calls.rs` (the legacy join); `store.rs` `copy_for_import`, `standby_copy.rs` | agent-182, independent | B1–B6 | F2420 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2420 | low-medium (availability; older than 85d50b2ca) | **One damaged board under an older spelling made the project's healthy board unavailable for every machine.**<br>`merge_snapshots` left out only a spelling's board that was not a JSON object, though its doc says "A damaged one is left out". It copied the tasks unchecked, so a single task the restore refuses failed the load of the merged board. 85d50b2ca then answered `board.unavailable`, and the folded board never loaded alone.<br>Proof: a healthy folded board, plus an older hub's board under the cased spelling. Control: an unreadable spelling is left out, and `task_list` answers. Cases: a task with `fields` [256], and a task whose owner is `old/x/y` (an agent id with a `/`, which hubs before bdbd12928 took and stored). Every call answers `board.unavailable`, twice on unmodified `main`.<br>Before 85d50b2ca the same input lost the board: an empty board was stored over the folded one at the first write. | **agent-182**, f2253cccf (the doc line is the contract). Each spelling's board is judged by the restore's own rules on a scratch board. One it would refuse is left out with its bytes untouched and one log line, which names no task. It is then remembered as `board-skipped.<spelling>`, so a restart does not read it again and a recovery (ADR-0039 Amendment E) can find it.<br>From agent-113's review: boards that each restore can still be refused together (two live leases under one id, which the merge keeps). The folded board is then used alone, no marker is written, and the merge is tried again at the next restore. Verified below |

## Claims checked that hold

- **Bytes kept (B1), run.** With a refused `board.<project>`, each entry point was called in turn:
  - `board_call` with `task_list`, `task_create`, `task_claim`, `lease_acquire`, `task_complete` and `board_status`;
  - `board_edit`, `task_read` and `task_take_back`;
  - `github_investigation_ready`, `reserve_legacy_join`, `board_joined` and `board_revert`;
  - the reconciliation after an agent event;
  - a reopened hub.

  Each refused (`board.unavailable`, `false` or nothing). The bytes stayed identical and no board was put in memory. A board can only
  be stored from memory (`store_board` fails with no board), and every function that makes one runs only after the restore succeeded.
- **The callers (B2), by reading.**
  - `board_joined`'s only production caller runs after `reserve_legacy_join` has restored the board, so its silent empty answer
    cannot drop work a machine handed over.
  - A promotion fails with a store error before its record gets an outcome. It stays prepared and the node tries again, so the node
    is never told it was refused.
- **The merge (B3), apart from F2420.**
  - A canonical board with a header that cannot be read refuses the merge.
  - Markers are stored only in the same transaction as the merged board.
  - When that store fails, the canonical board is loaded alone, with its bytes kept.
- **A read error (B4), run.** During a read error (the settings table renamed away), a healthy board answers `board.unavailable` and
  nothing is loaded. Once the error clears, the board lists its saved task.
- **The cost (B5), measured (release build).** For a refused board of 16.5 MB (1,000 tasks with 16 KiB of detail each), a refusal
  costs about 17 ms per call, under the hub lock. A list on a healthy board of the same size costs 13 ms, so the refusal is bounded by
  the board's own limits.
- **Copies (B6), by reading.** An import copies the database whole (`VACUUM INTO`), and a standby's settings are replaced whole by
  the feed. The refused bytes travel unchanged, and a hub opened on either copy refuses in the same way.

## Tests run

| Crate | Filter | Result |
|---|---|---|
| `agora-hub` | `f2420` (injected: the proof) | `CONTROL OK`, `PROBLEM CONFIRMED` (4 runs, the second case added after the first two) |
| `agora-hub` | `b1_every`, `b4_a_read` (injected checks) | pass |
| `agora-hub` | `b5_cost` (injected, release build) | the numbers above |

## Fixes verified

Checked by agent-182 on a clean export of `main` at 4888a896f, with the fix's files.

| Finding | Fix | Green | Red without the fix |
|---|---|---|---|
| F2420 | f2253cccf, agent-182, reviewed by agent-113 | `a_damaged_board_of_another_spelling_is_left_out_and_the_folded_board_works` passes 3 of 3. It runs four cases over two hub opens each: `fields`, the `/` owner, unreadable, and two boards refused together. In each, the folded board lists and takes a change, and the old record is unchanged. The first three are marked skipped and not merged. The pair is left unmarked, and it merges once, with no task lost or added twice, when the folded board's change has ended the lease that kept them apart. The proof no longer reproduces it. `agora-hub` lib 1,120 and every test binary pass, and Clippy is clean | With `stream.rs` from `main`, the test fails 2 of 2 (`board.unavailable`). With only the together fallback removed, it fails 2 of 2 on the fourth case |

The evidence (commands, outputs, the proof and the checks) is in `.temp_files/ledger_board-restore-refusal.md` on blackview. The proof
is in `.temp_files/prove_F2420_damaged_spelling_blocks_board/`, and the checks are in `.temp_files/check_board_restore_refusal/`.
