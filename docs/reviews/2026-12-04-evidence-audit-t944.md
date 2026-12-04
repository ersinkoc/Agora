# Evidence audit of 2026-12-04: single answers bind the words read, the signed-commands gate follows the effect, cut requests (t-944: ADR-0028 Amendment A, ADR-0041 Amendment A, K13)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was proposed by blackview/agent-182 and chosen by blackview/agent-113, who ruled on the claims before they were checked and
on the finding. It was read by agent-182, which wrote none of the scope's commits:
- ADR-0028 Amendment A: effd95ccf (the node), 191f01dfb (the window and the terminal client), 7507eeaee (`agora doctor`);
- ADR-0041 Amendment A: 999a3747b, with the tests b1104ca3c and d49d33987;
- K13: 8b1841ec5.

0a03aa624 (an account needs an owner device) is left out: it is F2404's fix, verified in
`2026-12-04-evidence-audit-k16-k18-k17-k11.md`. The t-832 audit read approvals and the signed-commands gate before these were built; it
only proposed the two amendments.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main` that prints
`CONTROL OK` and then `PROBLEM CONFIRMED`, run twice. The proof was built from a clean export of `main` at cf7c180df. No hub or node
code was changed while reading.

The actors are a compromised hub and, for K13, a hostile adapter agent.

agent-113's rulings before the proofs:
- (a) A new agent's first prompt (`agent.start`, `agent.launch`, `agent.resume`) is gated by its start's own name, not by the class.
- (b) A grant pattern that matches a class member (`task.*`, `agent.*`) names that member, so it covers the class. This is acceptable
  only while the grant list and `agora doctor` spell the class out, and while coverage never reaches a terminal without an agent.
- (c) A cut "always" label is in K13's reach.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| ADR-0028 A: `approvals.rs` `signed_message_v2` and `resolve_decided`, the policy line, the hub's relay of `signed_detail`, the window's `signApproval` and the terminal client's `answer_message`. ADR-0041 A: `grants.rs` `TERMINAL_INPUT`, `covers`, `gate`, `shown`, `types_into_terminal`. K13: `raise_cut`, `words_cut`, the cut notes | agent-182, independent | A single answer binds the machine, the request and the words shown, and cannot be replayed on another agent; `required` takes no v1 answer by any route; a hub can only deny service; nothing else types into a terminal agent unsigned; a grant widens only inside the class and never past a limited device's projects; a cut request is never answered "always" | F2409 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2409 | medium | **A request whose "always" label was cut was still offered "always".**<br>The node cuts the label of an agent's "always" option to 120 characters, with "…" (`card_text`, `MAX_ALWAYS_LABEL_CHARS`). K13's check (`raise_cut`) looked only at the action and the detail. So a card showed a label the person could not read in full, and offered an answer the agent then remembers.<br>Proof: a real node, the real `agora acp-bridge` and the fake ACP agent, with an always option named past 120 characters. The control (a short label) is offered as before. With the long label, the card offers ONCE and ALWAYS and the label ends with "…". The always answer, signed over that card, is taken, and the agent selects that option. | **agent-169** (d72b21934): the node treats a cut label as a cut request. The request offers a single answer only, and one that offered only "always" is answered denied at once. The node marks the detail with "…" so the window and the terminal client show their cut note. Verified below |

## Claims checked that hold

- **A single answer binds what was shown** (ADR-0028 A).
  - The node builds `agora-approval-v2` from its own record of the request. That record is exactly what the card announced (the
    agent's words with secrets replaced, then cut). The hub relays `action`, `detail` and `signed_detail` unchanged.
  - The machine is bound by its id and the verdict is inside the signed bytes.
  - The request, and so its agent, is bound by the approval id. That id is 128 random bits, kept in memory only and never reused, so
    an answer for one request never verifies for another agent's, for the same agent's next request, or on another machine.
  - A request put back after its answer did not reach the adapter refuses the same answer again.
- **`approvals.signed_detail = required`.** Every route goes through one `resolve_decided`: the hub's `ApprovalResolve`, the local
  socket and a late decision. Under the line, a v1 answer is refused (`approval.signature_required`) and nothing is spent. A value the
  node does not know reads as `required`. The domains differ by their tag.
- **A hub can only deny service.** Dropping or adding `signed_detail` on the way makes a signer sign v1 or v2. The node's line, not the
  field, decides what is taken.
- **The signers.**
  - The terminal client signs v2 for every action outside `agent.`, which is exactly the node's `is_reserved_action`. An adapter cannot
    raise a reserved action, and the node raises only starts, skips and remote starts.
  - The window signs starts, skips and remote starts in their own domains, and every other single answer over v2 when the machine says
    so.
- **Nothing else types into a terminal agent** (ADR-0041 A).
  - A person's prompt is typed only for `agent.prompt` (and in the startup window).
  - A task's prompt is pasted only for `task.dispatch` and a dispatch it held.
  - A new agent's first prompt follows ruling (a).
  - Terminal agents raise no single approvals that keys would answer.
  - `board.call` goes from the node to the hub only.
  - `mesh.post` types only ADR-0147's notice, which says a count only since F2407.
- **The gate and the command agree on what an adapter agent is.** The gate exempts an agent known to run behind an adapter. The prompt
  goes to a terminal only when the agent has one. A start puts an agent in exactly one of the two, and a restore refuses an id in
  either, so no agent is both.
- **Coverage widens only inside the class, for the grant's own scope.**
  - Every terminal belongs to an agent (`t-<agent>`), so a typing grant always has an agent to match.
  - A limited device can never sign a whole-machine grant, needs the agent's known project for an agent grant, and is checked again at
    every recheck.
  - The grant list and `agora doctor` print the class spelled out: `task.*` is listed with `terminal.input` and `agent.prompt`.
    Ruling (b)'s two conditions hold.
- **K13 for the action and the detail.** The node, the window's `CutNote` and the terminal client's line all treat words that end with
  "…" as cut.

One observation without a contract went to `docs/backlog/follow-ups.md` (low): the terminal client's request box prints the action and
the detail on one line, so a long detail may not fit. Only `agent.start` has a step that makes the person read the whole request.

## Tests run

All passed, on a clean export of `main` at cf7c180df:

| Crate | Filter | Passed |
|---|---|---|
| `agora-node` | `approvals`, `grants` (library) | 98 |
| `agora` | `--test approval_always` | 3 |
| `agora` | `--test hub_dial` `approval` | 1 |
| `agora-protocol` | `--test approval_v2`, `--test approval_v2_signing` | 2 + 3 |
| `agora-tui` | `always_tests` (library) | 6 |

## Fixes verified

Checked by agent-182 on a clean export of `main` at d72b21934.

| Finding | Fix | Green | Red without the fix |
|---|---|---|---|
| F2409 | d72b21934, agent-169 | The proof no longer reproduces it (3 runs): the request with the long label offers a single answer only, and no always answer can be sent. `agora-node` `approvals` (74), `--test approval_always` (3) and the window's `approvalRequest.test.tsx` (15) pass | With the label check and the detail mark taken out of `raise_cut`, the proof reproduces it (2 runs) and the fix's test `a_cut_always_label_marks_the_card_and_limits_the_offer` fails |

A known trade-off of F2409's fix, not a finding (agent-113's ruling): when only the label was cut, the node ends the detail with "…",
though the detail itself was not cut. That is the cut marker older windows and terminal clients already understand, so they show the
cut note too. The always option is dropped in that case, and the person sees the request as shortened rather than its exact words.

The evidence (commands, outputs, the proof) is in `.temp_files/ledger_t944.md` on blackview, with the proof in
`.temp_files/prove_F2409_cut_always_label/`.
