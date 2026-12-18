# 0164. A private clipboard across devices
Status: Accepted
Date: 2026-12-09
Board: t-5567
Accepted: 2026-12-09, maintainer approved the design and the additive clipboard protocol.

## Context

The person needs to move text copied in another application, terminal or device into an agent screen or text field. A window that shows an agent on a remote machine already pastes from the window device's clipboard. Opening a second window on a different device changes which operating-system clipboard is available. The paste should still go to the place the person chooses.

The web Clipboard API requires a secure context and has engine-specific permissions. Local copy and native paste fixes can ship under the current clipboard rules ([terminal fidelity](../ux/terminal-fidelity.md), [threat model T106](../security/threat-model.md)). They do not require a shared clipboard or a change to the protocol.

## Decision

1. **Make text available from any app.** The **Clipboard** command opens the person's clipboard in the window. **Add copied text** reads the device's clipboard after the person's action. A focused paste field accepts the device's normal Paste command when the browser cannot read through the Clipboard API. A desktop shortcut outside the window may offer the same explicit action after its registration and native permissions are reviewed separately. First ship text. Images and files need their own size limits and a later decision.
2. **Make the destination explicit.** From any enrolled window signed in as the same person, choose an item and **Copy** it to that device or **Paste here** into the field or pane the person chose. Capture the target when opening the clipboard and revalidate it before paste. If the pane changed or typing permission is gone, leave the item available to copy without entering it. A terminal uses its existing paste gate, including multiline confirmation when required. An agent conversation receives text in its draft for review. Paste never submits an agent prompt or sends Enter on its own.
3. **Ask once to enable it.** The clipboard is off by default. Once enabled, the window offers **Copy to your devices** on supported Copy actions. A separate setting may include ordinary Copy actions inside the window. Background capture of the operating-system clipboard is outside this decision. An explicit local Copy remains available when the hub or the shared clipboard is unavailable.
   *Amendment (the maintainer, 2026-12-11, t-6188):* ordinary copies are sent to the owner's enrolled devices by default. Enrolling a
   device stays the person's own step. Once a device is enrolled, every copy made in its window (the Clipboard tab's history: the
   copy key, Copy chips and menu items, the right-click Copy) is sealed and put, unless the person turns off **Send my copies to my
   other devices** on that device. A copy that looks like a password, token or key is never sent on its own: only that copy's own
   **Send** sends it. A copy is sent only while every enrolled device's key is one this device checked, and a copy taken from the
   shared clipboard is never sent back.
4. **Keep the clipboard private to the person.** A separate capability and append-only put, list, take and clear commands are available only to that person's signed-in, enrolled window devices. Matching a project, being a hub owner, watching an agent or holding a mesh identity cannot grant access to another person's entries. A window shows its own devices' items with their time and source where known. Source labels are optional and encrypted with the text.
5. **Keep only encrypted, short-lived data on the hub.** Use a reviewed, standard end-to-end envelope for an account's approved clipboard devices. Use a distinct encryption key to enroll each device under the existing device-trust flow. Require an authenticated enrollment by a device already approved for this clipboard. Existing signing keys identify the devices and are not repurposed as encryption keys. Decrypt only in the window. Use an account-scoped, memory-only hub buffer with a server-measured 15-minute expiry, up to 10 items and up to 64 KiB of UTF-8 per item before encryption. Enforce an envelope-size ceiling, rate limits and account scoping at the hub. Each put has an idempotency key and expiry. The clipboard store does not go into the event log, snapshots, app settings, telemetry, audit payloads or backups. Clear and device revocation remove the relevant live access immediately. Signing out clears local text and in-flight reads. The window requests clear of that person's shared items at sign-out while connected, with the expiry as the bound if the request cannot reach the hub.
6. **Keep it cheap.** Refresh on open and relevant changes while the clipboard is visible. The hub's expiry and deduplication are independent of clients; unavailable hubs cannot block ordinary copy or paste. When a device or capability is unavailable, the UI explains which local action is still available.

## Alternatives

- **A clipboard in hub user settings.** The existing per-person settings API persists ordinary preferences. Its current contract has no clipboard expiry, revocation or bounded in-memory storage, and using it directly would place clipboard data in the settings store.
- **A mesh channel.** Mesh content belongs to agents and may be retained or routed to their runs. The person's clipboard belongs to their enrolled devices.
- **Only the operating system clipboard.** This remains the direct path when the same window device is used for both actions. It leaves the second window dependent on that device's operating-system sync, including across operating systems and accounts.

## Verification before enabling

- Windows, macOS and Linux support adding text copied outside the window and using it in a second window on a different device, through both a remote terminal and an agent draft. Cover a browser which requires native Paste in the clipboard field and each desktop webview before claiming support there.
- Two users of one hub, a hub administrator signed in as a different person, an unenrolled device, a revoked device, a mesh identity and a sandboxed plugin receive no clipboard entries or plaintext. Test expiry, oversize envelopes, request replay and concurrent clear against a put. Check that logs, backups and event exports have no payload or source label.
- Switching the focused agent or revoking typing during a clipboard request cannot send bytes to another terminal. Refresh, reconnect, sign-out and older windows with no capability are covered.

## Implementation order

Write and review the additive wire schema and device enrollment design. Build the account-scoped hub buffer and window workflow once those checks pass. The independent local copy and paste repairs may ship first.

## Amendment A. The clipboard is on by default; where its checks stand (2026-12-13, t-6788)

Status: records what is built and tested; it changes no decision. The Paste matrix on macOS, Windows, Safari, Firefox and the desktop
app's webview is open (card t-6853), and a failing row there reopens decision 3.

The clipboard has been available by default since 2026-12-10 (`7093bde4d`), which removed the hub's `AGORA_TEST_CLIPBOARD` gate that
"Verification before enabling" stood behind, and the decision-3 amendment of 2026-12-11 (t-6188) sends ordinary copies to the person's
enrolled devices by default. The checks were run after the fact and are recorded in `docs/reviews/2026-12-13-clipboard-checks.md`:

- The hub's refusals each have a test through `Clipboard::command` (`crates/agora-hub/src/clipboard.rs`): a proof with another hub's
  audience, an old or future proof or none; another person's device, another device's key, a device never enrolled, a revoked device; an
  oversized command, preview, key or recipient list; a stale membership or clear generation; a replayed command; and expiry
  (`TTL_MS`). Each guard was switched off in turn and the test went red, except three the enrolled-device check also covers.
- A plugin has no clipboard capability (the closed list in `apps/web/src/plugins/capabilities.ts`, kept by `capabilities.test.ts`); a
  node never receives a clipboard command (it is refused as unsupported) and the mesh has no clipboard tool.
- On Linux in headless Chromium, `scripts/e2e-private-clipboard.mjs`, `e2e-clipboard-tab.mjs` and `e2e-window-clipboard.mjs` pass,
  including that a switch of panes, a refused paste and a missing typing grant send no terminal bytes.
- Not checked: reconnect, sign-out and an older window with no capability, and a clipboard command that names a node, have no test of
  their own (the review's "Gaps"); WebKit does not launch on the Linux test machine.

## Amendment B. Remove takes a shared item off every device, and the item names the device it came from (2026-12-18, t-10571)

Status: Accepted 2026-12-13 in substance (the maintainer, seventh round item 26 (a), t-6693: "an ADR-0164 amendment and the additive
clipboard delete command and sending-device label"); this text gives the exact schema it approved, and is built after the leader
confirms that it is what item 26 (a) covers.

**Why.** The Clipboard tab's **Remove** on an item from another device hides it in this window only (`sharedClipboard.ts` `hide`, held
in memory): the hub keeps it for its 15 minutes, every other device still lists it, and this window shows it again after a reload. The
protocol has `clear` (every item) but nothing for one item. A person who sent a copy by mistake (a token the password check did not
catch) has to clear everything or wait.

### Decisions

1. **A per-item remove.** A new operation `ClipboardRemove { bytes item_id = 1; }` in `ClipboardCommand.operation` as `remove = 11`.
   It is signed like every operation (the proof's tag is 11, then the item id with its length), so only an enrolled device of the
   signed-in person can send it, under the same proof age, nonce, rate and size checks. The hub takes the item out of that person's
   buffer; every device's next `list` no longer has it, and a `take` of it is refused as for an expired item. Any enrolled device may
   remove any of the person's items (as any may `clear` them all): the clipboard is one person's, and the sender's own device is not
   special.
2. **A removed item cannot come back.** The hub keeps the item id in its recently-seen ledger (as it already does for an evicted,
   expired or cleared item), so a retried `put` of the same id is answered with its original expiry and is **not** put back. Remove
   does not advance the clear generation: other devices' puts in flight are not refused because of it.
3. **The answer.** `ClipboardResult.remove = 6`, `ClipboardRemoveResult { bool removed = 1; }`: `true` when the item was there,
   `false` when it was already gone (expired, removed by another device, cleared). Both are success: a remove is idempotent, so a
   window that retries after a lost answer is never told it failed.
4. **Capability.** A hub that handles it advertises `clipboard.remove.v1` beside `clipboard.v1`. A window that does not see it keeps
   today's behaviour (Remove hides the item in this window only) and says so in the item's menu; it never sends `remove` to a hub
   without the capability.
5. **The sending device's label.** When the window seals a put, its preview's `source` gains `device`: the name the person gave this
   device (the device-trust label), as `ClipboardSource` already allows (`device`, `machine`, `agent`). It is encrypted with the
   preview, so the hub never sees it, and it survives a reload because it comes from the item, not from the receiving window's memory.
   No schema change for it. A window that cannot open the preview shows no label, as today.

### Approved schema

| Item | Where | Checked free on `main` (2026-12-18) |
|---|---|---|
| `ClipboardCommand.remove = 11` (`ClipboardRemove`, 1 field) | `clipboard.proto` | the `operation` oneof ends at `challenge = 10` |
| `ClipboardResult.remove = 6` (`ClipboardRemoveResult`, 1 field) | `clipboard.proto` | the `result` oneof ends at `challenge = 5` |
| capability `clipboard.remove.v1` | hub `Welcome` | not used |

Append-only, with golden fixtures for a remove and its two answers. `docs/specs/protocol.md` "Cross-device clipboard" gains the
operation and its signed bytes; the threat-model row T139 gains: "a remove is one of the person's enrolled devices' signed operations;
the removed id stays in the recently-seen ledger, so no retry renews it".

### Tests (build)

- Hub: a remove by an enrolled device takes the item off every device's list; `removed: false` for a missing, expired or removed id;
  a retried put of a removed id is not listed again; another person's device, an unenrolled or revoked device, a stale or replayed
  proof are refused and the item stays; remove leaves the clear generation as it was.
- Window: Remove sends `remove` where the hub advertises it and the item is gone after a reload; without the capability it hides the item
  locally and the menu says "only on this device"; a put carries `source.device`, and a receiving window shows it after a reload.

### Alternatives considered

- **A per-device hidden list on the hub.** Keeps an item that one device no longer wants on the others; the person asked for Remove,
  and the item is theirs on every device.
- **Clear only.** Takes every item; a person who sent one wrong copy loses the others.
- **The device label in plain text on the hub.** The hub would learn which device sent each item; the sealed preview already has a place
  for it.
