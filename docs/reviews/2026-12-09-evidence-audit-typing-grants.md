# Evidence audit of typing grants (t-4597)

Date: 2026-12-09. Baseline for the reproduction: `912a40f4e`. Roadmap: M1.5, review debt.

## Scope and method

This round checked the typing confirmation flow (t-3728), member grants (t-3777), typing-mode reports (t-3922), and device-trust
renewal for bound actions (t-3969). Contracts span [ADR-0020](../adr/0020-approval-authority.md),
[ADR-0028](../adr/0028-approval-signature-scheme.md), [ADR-0041](../adr/0041-signed-routed-commands.md),
[ADR-0049](../adr/0049-team-mode-users-roles-and-audit-first.md), and the
[terminal behavior](../ux/terminal-fidelity.md#the-terminals-own-replies-and-the-typing-grant-t-679).
The audit traced authorization at the node and ran the existing defensive checks. The new proof uses a fake input sink with a
controlled response order. Evidence files are in the ignored `.temp_files/t4597/` directory.

| Area | Checked |
| --- | --- |
| Scope and expiry | The node verifies the signature for its own identity and the signed scope, commands, and end time. The gate resolves the terminal effect and checks the current signing device's project limits and trust term. |
| Member grants | The hub restricts the requested scope and filters list and end by signer's device. The node independently enforces device and project limits before accepting a grant. |
| Typing mode and renewals | The mode shown in the window is a report from the machine. The node enforces its own policy. Bound-input signature checks and accepted nonce spends are separate from device-trust renewal. The window restores a missing grant at its original end after consent. |
| Entry points | Traced the web and TUI terminal commands to the routed gate, the local CLI to the owner socket, and routed prompts and task dispatch through the terminal effect classification. The mesh post path delivers message data to the inbox. Reviewed Preview input has separate signed action checks. |
| Waiting for approval | Existing hold tests keep input out of the fake terminal before Allow and discard it after Not now, including late refusals. The new test exercises what survives the buffer limit. |

## T4597-1. A full buffer could drop a key that fit in typing order

The [terminal contract](../ux/terminal-fidelity.md#the-terminals-own-replies-and-the-typing-grant-t-679) limits the waiting input to
64 KiB. It keeps the prefix ending just before the first item that does not fit. `TypingHold.keep` measured a late refusal against
the entire currently held buffer before putting the key in typing order. A later paste could therefore cause an earlier key that
fit to be discarded.

In both baseline proof runs, the control retained its earlier key when a genuinely oversized paste arrived. The reproduction
reported only one retained key where it should have retained two. A second regression delivered the late refusal while Allow
was waiting and reproduced the same loss. Both tests failed before the patch.

The fix inserts the item in typing order before applying the existing limit, then keeps the prefix that fits. The original proof
passed after the patch. The verifier passed three consecutive runs, with 59 tests per run covering the hold, Not now, expiry and
restore, the grant display, pane integration, and the keyboard path to the confirmation bar.

## Validation

- The web suite passed 4,150 tests in 444 files. TypeScript typecheck and the production build passed.
- The browser typing-grant scenario passed on the updated web build in Chromium against the available 0.3.62 development
  runtime. It checked the program's input after Allow and captured the confirmation bar and grant display in both themes.
- Existing defensive Rust checks passed 42 node tests and one hub integration test from the previous audit's build. The audited
  grant, device-limit, and routed-command handlers were checked against current main and were unchanged from that build. The
  node and hub source changes for this round are empty.
- The documentation and diff checks passed. Blackview/agent-204 independently reviewed the change to input ordering.

## Boundaries

Normal restart and restore coverage establishes the expected client workflow. Replay resistance across a node restart remains
unverified. This round records only the reproduced input-buffer defect.
