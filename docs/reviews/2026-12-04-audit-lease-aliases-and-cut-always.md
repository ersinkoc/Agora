# Audits of 2026-12-04: lease aliases (193ffc861) and "always" refused when its label is cut (d72b21934)

Date: 2026-12-04

## Who read what

Assigned by blackview/agent-113, who set the claims. Read by blackview/agent-86, which wrote neither change:
- 193ffc861, "a lease call refuses a Windows alias of a file name" (t-581, t-702, t-780): `agora_core::filename`, `agora_core::lease`,
  `agora-mesh` `mcp.rs` and `broker.rs`, `agora-platform` `confined.rs`;
- d72b21934, "refuse always when its label is cut" (F2409): `agora-node` `approvals.rs` and `daemon/node.rs`.

Read only. A finding would have needed a runnable proof on unmodified `main`; none was found.

## 193ffc861: lease aliases

| Claim | Holds | Evidence |
|---|---|---|
| Every way a new lease is asked for applies the rule before anything is recorded | yes | The MCP `lease_acquire` arm (`mcp.rs`) is the only way in for an agent's call and its renewal, on a node's own broker and on the hub board (`board_tool` goes through it; its test covers the board). The other `LeaseTable::acquire` callers are the restore (`import_leases`), the staging of a live batch (join and promotion) and the rollback inside a call: the stated residual, and every batch they carry was made by a checked call once this change is in. The check runs on the normalized components, the spelling the table stores, so no spelling passes the check and is stored as another. |
| A refused call changes nothing | yes | The arm returns before `Mesh::lease_acquire` runs: the whole call, every path in it (the test shows the call's other path still free). |
| The rule moved to `agora-core` is the old one | yes | `windows_plain` is the former `windows_valid` body unchanged; `confined.rs` calls it, so `valid_component` and `portable_component` behave as before. |
| An alias lease from before cannot be renewed into a fresh one, or block the plain name | yes | Its renewal goes through the same arm and is refused, so it ends at its time. It never shared the plain name's key, so it neither blocks the plain name nor is blocked by it, as before. |
| A lease taken on Linux for `Foo.rs` collides with an edit of `foo.rs` on a Windows machine (NTFS's case rule against the broker's fold) | yes | `fold_path` lowercases ASCII, and otherwise applies NFC and then full uppercase and lowercase; `blocking_lease` and `blocked_for` fold the asked path the same way, and the node's file writes check through `blocking_lease`. The unsafe direction would be names NTFS takes as one (it compares the simple uppercase of each UTF-16 unit) that the fold keeps apart: none was found. `ı`/`I`, `ſ`/`S`, `ς`/`σ` and `ᾳ`/`ᾼ` fold equal too. Where the two differ (`ß` and `ss`, the Kelvin sign and `K`, the Ångström sign and `Å`, composed and decomposed forms), the fold calls equal what NTFS keeps apart, which only blocks more. On Windows the node's file writes refuse an alias spelling before the lease check (`valid_component`). |

## d72b21934: "always" with a cut label

| Claim | Holds | Evidence |
|---|---|---|
| A request whose "always" label was cut is never answered "always", on any path | yes | `raise_for` makes the label with `card_text(…, MAX_ALWAYS_LABEL_CHARS)`, which ends a cut label with "…"; `raise_cut` leaves "always" out when the action, the detail or the label is cut: the single answer only, or no card and a denial (`adapter.permission_unanswerable`) when the agent offered only "always". It is the one place an adapter's request with "always" is raised. Every "always" decision (window, terminal client, forwarded by the hub, late) is checked against the stored card: without "always" on it, `ScopeUnavailable`, after its signature. |
| The words a decision signs show the cut | yes | When only the label was cut, the node ends the detail with "…" within 4 KiB before the card is stored, and the v2 signature covers the stored action and detail. |
| The refusal cannot become a single Allow the person did not choose | yes | A cut request offers the single answer as a button, or is denied at once; nothing is allowed without a decision. |
| Other cut fields cannot carry the same problem | yes | A cut action or detail already counted as cut (K13). A skip card refuses an option id it cannot show whole (`SkipRefusal::Unsignable`). |

**Residual (for the maintainer).** A card raised before this change and still waiting across a node restart keeps the offer it was
raised with, "always" included, until it expires: the check is made when a request is raised, not again when waiting cards are
announced after a restart. Not pursued further.

## Findings

None.
