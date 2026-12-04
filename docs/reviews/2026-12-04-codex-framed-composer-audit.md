# Evidence audit of 2026-12-04: the Codex framed composer and the Enter on a typed prompt (2b3cbb2a6)

Date: 2026-12-04

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

The scope was proposed by blackview/agent-182 and chosen by blackview/agent-113, who added a case to the claim and accepted the result.
It was read by agent-182, which did not write 2b3cbb2a6 (Codex 0.174's framed composer as a `[[typed]]` rule, `typed_framed_prompt_box`).

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main` that prints
`CONTROL OK` and then `PROBLEM CONFIRMED`, run twice, and only if a real Codex screen can reach it. The check was built from a clean
export of `main` at 8b33a99c5 (`codex.toml` 2026.12.04.4). It is an external crate that uses the real `Detector::typed`,
`Detector::input_box` and `AlacrittyTerminal`, on a 100 × 24 screen. All screens are synthetic or are the shipped fixtures. No node code
was changed while reading.

The gate under test is ADR-0057's, before the node presses Enter on a prompt it typed (`supervisor::config::screen_check`, `shows`). It
needs all of these, on several looks in a row (`spawn.rs`):
- a `[[typed]]` rule matches the bottom twelve non-empty lines;
- the capture of the last `› ` row (`input_box`) equals the typed text, with all whitespace removed.

The node types at all only in an agent's startup window (ADR-0145; ADR-0147's notices go through it), and only after `[[ready]]`
matched the empty composer.

## The claim

No screen content that the agent's output, or another program in the pane, can draw makes the gate pass in either case:
- when the composer does not hold exactly the typed text;
- when a dialog, a menu or a popup would take the Enter.

agent-113 asked for these crafted bottoms: a box drawn by tool output, a stale frame above the live bottom, wide characters, a cursor
outside the frame, and a fake `? for shortcuts` footer drawn by output.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `codex.toml` `[[typed]]` (`typed_prompt_box`, `typed_framed_prompt_box`), `input_box` and `[[ready]]`; `Detector::typed`, `Detector::input_box` (`rules.rs`); `screen_check` and the startup gate; the 0.174 fixtures | agent-182, independent | The gate passes only for the composer that holds exactly the typed text at the bottom, with nothing else taking the keys | No finding |

## What was run

Two runs, the same each time.

**Controls.** The captured `typed_framed@100x24` passes the gate, with the box holding the typed text. The captured empty composer
(`ready_framed@100x24`) does not pass.

**Refused** (no Enter):
- a stale composer frame above a live approval dialog;
- a composer drawn by output while Codex works, with the real one below holding other text;
- a composer drawn by output while Codex is idle. The typed rule matches the real composer below it, but the box is that real last row,
  which holds other text;
- a fake `? for shortcuts` footer drawn by output under a drawn box;
- someone else's keys after the typed text, and before it;
- a wide character added in the box;
- a slash-command popup under the composer, where Enter would pick the popup's row;
- the text wrapped onto a second row.

**Passes, as expected.** The typed composer with the cursor parked outside the frame. The cursor is not part of the gate, and the screen
is the composer holding the text.

**Passes, constructed.** A screen that puts a dialog's footer above the last twelve non-empty lines, and ends the dialog's body with a
drawn rule line, `› ` and the typed text, a rule line and `  x · y`. It is not a finding, because no Codex screen has that layout:
- every captured Codex dialog was rendered (the hook review, its detail and its menu, folder trust, update, MCP tool approval and the
  command approval), and each ends with its own key-hint footer as its last non-empty line;
- their untrusted text (a command, a tool's arguments, a hook's command) is indented, above their options and footer;
- Codex indents what the model writes in its history, so model text never puts `─` or `›` in the first column;
- the node types only in the startup window, before any model output.

## Observations

- **O1.** Several 0.174 footers have the status line's shape `  X · Y`: `  t trust · esc back`, `  enter confirm · esc skip` and
  `  t trust all · enter review · esc close`. So the framed rule's real anchor is the rule line, `›` row and rule line in the first
  column, not the status line under them.
- **O2.** The rules' `not` list names `t trust all`, but not the hook detail's footer `t trust · esc back`. That screen is refused only
  because it has no frame, so this matters only if a later Codex frames its dialogs.
- **O3, an open question.** The typing is gated by `[[ready]]` only when it starts. A dialog that appeared between that check and the
  typing would take the typed letters as its keys. The worst case is the hook review's detail screen, where `t` trusts a hook. Whether
  any dialog can appear after the empty composer needs a real Codex startup. It is recorded in `docs/backlog/follow-ups.md`.

## Tests run

All passed, on a clean export of `main` at 8b33a99c5:

| Crate | Filter | Passed |
|---|---|---|
| `agora-adapters` | `--test shipped_manifests` (with `codex_framed_composer_does_not_confirm_an_edit_or_two_prompt_rows`) | 8 |
| `agora-adapters` | `rules` (library) | 2 |
| `agora-node` | `spawn::` (library) | 12 |

The evidence (commands, outputs, the check and its fixture dump) is in `.temp_files/ledger_codex-composer.md` on blackview, with the
check in `.temp_files/check_codex_composer/`.
