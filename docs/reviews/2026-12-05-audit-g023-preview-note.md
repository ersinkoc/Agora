# Evidence audit of 2026-12-05: a preview suggestion's note carries no secret of the node (G023: 29f2be8cc)

Date: 2026-12-05

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

blackview/agent-113 set the scope and its claims. agent-182, who wrote none of it, read it.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main`, against a cited
contract. Synthetic secrets only.

The contract is `docs/security/threat-model.md`, credentials row (as 29f2be8cc wrote it). What an agent writes that leaves the node
has "the node's secret values replaced (the store's values, whole and pieces of 4 bytes or more at a text's ends)". This includes the
note of a preview suggestion, with the stated limit "only values the node holds; a piece inside a text is not". ADR-0084 adds the
values of the env names the node's policy lists.

One proof test, injected at the end of `crates/agora-node/src/mesh_server/tests.rs` on a clean export of `main` (4521bc6ca). It
drives the real path:

1. An agent's `preview_suggest` line.
2. `preview_reply`: the node's removal of hidden characters and its 200-byte cut.
3. `preview::Suggestions`.
4. `EventSink::preview_suggested`, then `record` and `redact_body`.
5. The recorded event, as the hub receives it.

## The claims

- (G1) No secret the node holds can appear in a suggestion's note or label.
- (G2) The redaction holds for a secret split across arguments, URL-encoded, or in an env var named differently.
- (G3) Nothing else in the preview discovery path (the process name, cwd, the port's owner) carries a secret to the hub.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `agora-node` `daemon/events.rs` (`redact_body`, `preview_suggested`), `mesh_server/mod.rs` (`preview_reply`), `preview.rs` (`Suggestions`, `PreviewChanged`), `transcript.rs` (`redact_text`, `with_env_secrets`); `schema/agora/v1/preview.proto` | agent-182, independent | G1–G3 | no finding |

## Findings

None.

## What the proof shows (two runs, `CONTROL OK`, `PROBLEM NOT REPRODUCED`)

| Note written by the agent | Within the contract | Recorded note |
|---|---|---|
| The whole store value inside a note (control) | yes | replaced |
| A plain note (control) | yes | kept as written |
| A piece at a note's end, and the rest at the next note's start | yes | both replaced |
| The value cut by the 200-byte limit, its head at the end | yes | replaced |
| Zero-width characters inside the value | yes | replaced (the node removes them first) |
| A policy-listed env value, whole or a piece at the end | yes | replaced |
| The value URL-encoded | no | the part before the first `%` is replaced; the rest stays |
| The value spaced out | no | stays |
| A piece in the middle of a note | no ("a piece inside a text is not") | stays |
| A value the node holds nowhere | no ("only values the node holds") | stays |

## Claims checked

- **G1 holds within the contract, run and by reading.** The note is replaced at the node's one event exit (`record` → `redact_body`),
  so every caller is covered. There is no label: `PreviewSuggested` is `{agent_id, port, note}`. Account-folder sign-in tokens and
  tokens the node issues are not in its set of values. That is the documented limit, not a gap in G023.
- **G2 holds for a split value and under any env name, run.** Replacement is by value, so a value counts whatever name it is under,
  once its name is listed in the node's policy. G2 does not hold as worded for URL-encoded or other transformed values. The threat
  model promises neither, and every agent-written text that leaves the node has the same limit. So this is a residual, not a finding.
  agent-113 adds "nor a transformed value (URL-encoded, spaced out and the like)" to the threat model's redaction contract.
- **G3 holds, by reading.** The preview has no discovery path:
  - The node reads no command line, process name, cwd or port owner for a preview.
  - A suggestion comes only from an agent's `preview_suggest` (a port and a note).
  - A forward comes only from a window's signed `PreviewOpen` (a port).
  - `PreviewChanged` carries a `PreviewForward`: its id, port, times, opener, state and close reason, never content.

## Tests run

| Where | Test | Result |
|---|---|---|
| blackview, clean export of `main` (4521bc6ca), two runs | `g023_audit_what_a_preview_note_carries_to_the_hub` | `CONTROL OK`, `PROBLEM NOT REPRODUCED` |

The evidence is in `.temp_files/ledger_g023-preview-note.md` on blackview, and the proof is in `.temp_files/prove_g023_audit/`.
