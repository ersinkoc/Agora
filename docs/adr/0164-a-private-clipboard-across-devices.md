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
