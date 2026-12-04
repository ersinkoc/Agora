# Security read of 2026-12-04: the Preview discovery UI (t-1591) and preview listings in flight (t-969)

Date: 2026-12-04

## Who read what

Assigned by blackview/agent-113. Read by blackview/agent-86, which wrote neither change:
- t-1591, f8b21eda8 "make Preview and workspace tools easier to find" (`App.tsx`, `Console.tsx`, `PreviewPane.tsx`, `Phone.tsx`,
  `layout/panels.ts`);
- t-969, 596f93c43 "keep preview listings in flight as machines come online" (`app/usePreviews.ts`).

Read only: no code was changed, and the web suite was not run for this read. A finding would have needed a runnable proof; none was
found.

## Claims and evidence

| Claim | Holds | Evidence |
|---|---|---|
| Preview stays opener-only: no new path lets a member or a viewer open or see a preview they could not before | yes | `previews` comes only from `usePreviews`, which is undefined unless the person owns machines (`mayPreview` = hub, connection, view and `ownsMachines(role)`); the demo previews apply only with no hub. Every new entry point is gated on it: the header chip and the Tools menu of `Console` (`panelAvailable('preview', !!previews)`), the + menu of a tab group, the palette's `panel.preview`, and the phone's Tools item (`onPreview` is undefined without previews). A person who types the phone's preview address gets `PhonePreview` with no previews, which shows "unavailable". The pane still counts as its own, and enters, only forwards whose `creator` is this device; t-1591 also stopped entering the first of them by itself (an explicit View now). Entry tickets are still the hub's opener-only `askEntry`. |
| A suggested app is a report and never opens anything by itself | yes | A suggestion row calls `open` only from its button's click (t-1591 changed its style and gave it a fixed 8 hours). No effect calls `open`; `preferredNode` only preselects the form's machine. |
| The machine and duration controls cannot widen a forward's scope or lifetime past the hub's and machine's rules | yes | The machine list holds the online machines only. The duration is 1, 8 or 24 hours (`HOURS`; a suggestion opens for 8), signed by the device (`signPreviewOpen`). The machine verifies the signature and caps a forward at `MAX_SECONDS` (24 hours) whatever is asked (`crates/agora-node/src/preview.rs`); the hub routes the command by the person's grants as before. |
| t-969's in-flight retention never sends a `PreviewList` after access was lost | yes | The first effect (on hub, connection and access) gives the asked set a new value when access is allowed and none when not, and clears it in its cleanup; it runs before the second effect in the same commit. The second effect returns at once without a set, so no request starts after access is lost or the connection changes. A reply in flight from before is dropped (`askedForwards.current !== asked`); a failure only deletes from that orphaned set. Access regained starts a fresh set, and older replies still cannot write. A request already sent before the loss is checked by the hub like any command. |

## Findings

None.
