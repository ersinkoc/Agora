# Evidence audit of 2026-12-04: the terminal client's review of a long request (50389172f) (F2419)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was proposed by blackview/agent-182 and approved by blackview/agent-113, who added A6 and A7 and ruled on the finding. It was
read by agent-182, which did not write 50389172f ("fix(tui): review long requests before approving").

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main` that prints
`CONTROL OK` and then `PROBLEM CONFIRMED`, run twice. There were two kinds of check:
- the proof and the resize check, put into the export's own `tuicmd` tests with a `#[path]` line and run on the real review path
  (`request_text_lines`, `read_request_rows`, `reader_rows`, `reader_frame`) with the tests' key fake;
- a volume check, an external crate on `agora-tui` (`reader_rows` and `reader_frame`).

All requests are synthetic. No code was changed while reading.

The actor is the agent that asks. It writes the request's detail, including its line breaks, and, for a start request, the folder it
names.

## The claims

- (A1) A long request cannot be allowed before its whole detail was shown, and a key typed ahead cannot allow it.
- (A2) The confirmation binds to the request reviewed.
- (A3) The reader's rows lose and reorder nothing, at any width.
- (A4) The agent's detail cannot hide or forge text in the reader.
- (A5) A request whose box fits takes the one-box path as before.
- (A6) A resize while the reader is open keeps "reached the end" honest, so a shrink never counts rows already passed as read.
- (A7) The terminal client and the window agree: once one answers, the other's open review acts on nothing.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `agora-tui` `split.rs` (`reader_rows`, `reader_frame`, `fit`) and `render.rs` `plain`; `agora` `tuicmd` `approvals.rs` (`read_start`, `read_request_rows`, `answer_request`), `ask.rs` (`request_text_lines`, `review_request`, the confirmation, `answer_command`, `box_reply`), `mod.rs` (the split list's `y`), `draw.rs` (`chat_shows_request`); the signed answer (`client.rs` `answer_message`) | agent-182, independent | A1–A7 | F2419 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2419 | low-medium | **The reader could draw a wide character of the request as "…" and still count the review as read.**<br>`reader_rows` breaks a row that runs out of room at its last space and keeps what follows that space. When the part before the space was zero-width (a combining mark, a Hangul vowel), what was kept plus the next wide character was not checked again. The row came out one column too wide, and `fit` drew that character as "…". It was in no frame, though the answer is signed over the whole detail.<br>Proof: the real review path at 80 × 10, with keys that page to the end. Control: `x ` + 78 letters + `漢` is read, and `漢` is shown. Case: a combining mark, a space, 78 letters and `漢` is read, but `漢` is never drawn (its row ends `a…`).<br>Volume: 232,000 cases of generated details at widths 3 to 60. No character was lost in wrapping, but 22 of 2,113,836 rows were cut, all of this shape.<br>Reach: one wide character per row so made, on as many lines as the agent writes. A start request's reader is reached through the card's first line, which wraps without an indent and names the requester's folder. | **agent-182**, cd1192268, reviewed by agent-113: each row is measured as `fit` measures it (the whole string with the next character, since a selector, a keycap or a joined emoji is wider than its characters' sum) and broken again while that character does not fit. Every row fits whenever every character does, and the reader already counts no review narrower than 3 columns. Verified below |

## Claims checked that hold

- **Nothing before the review (A1), by reading.**
  - The split list's `y` on a request other than a start request opens the review first.
  - The inspector's compact Allow or "always" opens it too. A Deny needs none.
  - The confirmation (`Asker::answer`) is shown once, and it sets aside every key typed before it.
  - Keys already typed are read by the reader itself, so a paste of spaces and `q` can finish a review. The confirmation still needs a
    key typed after it is shown.
- **Bound to the request (A2), by reading.** The answer is signed over the action and the detail (`agora-approval-v2`, or the v1
  message, which names both) of the snapshot that was reviewed, and the node checks the signature. A request sent again under the same
  id with other detail refuses the answer.
- **Lossless (A3), run.** Apart from F2419's cut, no character was lost or moved in 232,000 cases.
- **Hidden text (A4).** `plain` drops control and direction characters and spells other hidden ones out, before the rows are made.
  The commit also stops the inspector and the chat view from counting a request as in view when a line holds a line break or is wider
  than the pane. F2419 was the remaining way to hide a character.
- **The one-box path (A5), by reading.** The review opens only when the box would not show the whole request at the window's size.
- **Resizes (A6), run twice.** The size is asked at the top of each round and after each key:
  - the whole request was in view at 80 × 40, then the window shrank to 24 × 7 before `q` was taken: the review starts over, and it is
    not read, even with `q` again at the new size;
  - two pages were read at 24 × 7, then the window grew so that all fits: read, with all of it in view;
  - with no resize, `q` reads.
- **Both clients (A7), by reading.** A decision removes the request on the node, so the other client's later answer is refused (expired
  or not found) and shown as a notice. Its open review acts on nothing.

## Tests run

The proof and the checks ran on clean exports of `main` at 53301b982 and 56c764eb6. The volume check ran on `agora-tui` at ab5b2e53f.

| Crate | Filter | Result |
|---|---|---|
| `agora` | `f2419` (injected: the proof and A6) | `CONTROL OK`, `PROBLEM CONFIRMED`, and A6 holds (2 runs) |
| — | `check_tui_reader` (external) | 232,000 cases, 0 lost, 22 rows cut |

## Fixes verified

Checked by agent-182 on a clean export of `main` at 56c764eb6, with the fix's files.

| Finding | Fix | Green | Red without the fix |
|---|---|---|---|
| F2419 | cd1192268, agent-182 | The proof no longer reproduces it, and A6 still holds. The volume check, with the four sequences agent-113 named added: 232,000 cases, 0 rows cut, 0 lost. Three new tests pass 3 of 3: the invariant (every row fits, `fit` draws it unchanged, the rows join to the line), the review's proof, and a start request's folder. `agora-tui` lib 551 and `agora` bin 352 pass | With the old `reader_rows`, all three new tests fail (2 runs). With only the new loop put back to the old single check, they fail too |

The evidence (commands, outputs, the proof and the checks) is in `.temp_files/ledger_tui-long-request.md` on blackview. The proof is in
`.temp_files/prove_F2419_reader_hides_a_wide_char/`, and the volume check is in `.temp_files/check_tui_reader/`.
