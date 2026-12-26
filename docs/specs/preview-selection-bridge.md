# Preview selection bridge, version 1

Status: Accepted contract under [ADR-0153](../adr/0153-run-bound-preview-feedback-input.md), for ADR-0152/A. This document defines the
implementation contract; the inspector is not shipped by this approval record.

## Scope and distribution

The app voluntarily installs a development-only, framework-independent inspector. Proposed source location:
`packages/preview-inspector/`, a versioned ESM `inspector.mjs`, declarations and shared `protocol.mjs`. No runtime/framework
dependency, automatic installation or publication. Importing the module has no effect; the development app calls
`installPreviewInspector({ parentOrigin })` and retains its disposal function for HMR/unmount.

`parentOrigin` is an explicitly configured canonical HTTP(S) origin. It has no credentials, path beyond `/`, query or fragment.
Wildcard, opaque origins and values learned from a query parameter, referrer or parent message are refused. At top level the
inspector stays inert. The app must guard the import/install in its development build, before normal app event handlers mount;
the SDK must not silently decide a production build is a development build. Production-build exclusion is an integration check.

The source of truth will be `schema/preview-inspection/v1.json` with golden valid/invalid JSON fixtures. It defines exact message
shapes, constants and fixed reason codes; the dependency-free validator and declarations must pass the same conformance fixtures.
Version 1's meaning/shape is immutable; another shape needs a new negotiated version. Browser APIs remain the runtime boundary.

## Identity and bootstrap

The trusted parent starts a session only on its own **Select an element** control. It knows the current forward, opener device,
iframe element, exact preview origin and navigation generation. None is accepted from a page-supplied identity.

1. Parent sends `hello` with `postMessage` to that exact preview origin.
2. The SDK requires `event.source === window.parent` and its configured parent origin. It replies `ready` to that exact origin.
3. Parent requires `event.source === iframe.contentWindow`, expected origin and the pending session/generation. It then transfers
   exactly one fresh `MessagePort` in `connect`, with the SDK's document nonce.
4. SDK repeats the window/source/origin checks, requires the pending session/document/generation and one transferred port, binds it
   and answers `armed`. Selection begins only then.

Port messages do not provide useful source/origin identity. Their association comes from that validated bootstrap and the bound
session/document/generation closure. A session is never transferred to another frame or document. A page that knows its own session
nonce still has no authority to send a prompt: every result is untrusted data shown in the parent.

Every message is a plain object with exactly its declared fields. Common fields:

| Field | Type and value |
| --- | --- |
| `bridge` | string `preview-inspect` |
| `version` | integer `1` |
| `type` | one of the directional message types below |
| `session` | 128 random bits encoded as exactly 32 lowercase hex characters, freshly chosen by parent per Select |
| `generation` | parent-owned nonnegative safe integer; never adopted from an unsolicited page message |

`document` is a fresh 128-bit nonce, also 32 lowercase hex characters, chosen by the SDK per installation/document.

| Direction | Type | Additional fields |
| --- | --- | --- |
| Parent window to page window | `hello` | none |
| SDK window to parent window | `ready` | `document` |
| Parent window to SDK window | `connect` | `document`; exactly one transferred port |
| SDK port to parent port | `armed` | `document` |
| Parent port to SDK port | `cancel` | `document` |
| SDK port to parent port | `selected` | `document`, `element` |
| SDK port to parent port | `ended` | `document`, `reason` |

`ended.reason` is one of `cancelled`, `timeout`, `navigation`, `unsupported`, `invalid`, `rate_limited`, `disposed`. No human text or
arbitrary error parameters come from the SDK. Human instructions and errors live in the parent window's Fluent locales.

The `element` object has exactly:

| Field | Type and bound |
| --- | --- |
| `tag` | lowercase ASCII HTML tag hint, at most 64 UTF-8 bytes |
| `role` | string of at most 64 UTF-8 bytes, or `null` |
| `selector` | structural selector hint of at most 2 KiB UTF-8, or `null`; omit an overlong hint rather than cut it |
| `text` | displayed text of at most 4 KiB UTF-8, or `null` |
| `textTruncated` | boolean |
| `path` | pathname hint of at most 2 KiB UTF-8, no query/fragment |
| `pathTruncated` | boolean |
| `rect` | exact object `{x, y, width, height}`; finite numbers, absolute value at most 1,000,000 CSS px; nonnegative width/height |

One full message is at most 16 KiB UTF-8 in its canonical JSON representation. Reject unknown fields, arrays in object positions,
null envelopes, blobs, typed arrays, recursive structures, non-finite numbers and unexpected transferred ports. Check primitive
types and individual bounds before serializing; do not recursively serialize an arbitrary received object to decide whether it is
small. Limits on retained/processed data cannot bound the browser's structured-clone delivery cost for hostile traffic.

Bootstrap times out in two seconds. Selection mode expires after 60 seconds. One selected result is accepted per explicit session;
a duplicate result, malformed traffic or more than 10 messages in one second closes inspection with a stable reason. The
window counts what it sends and starts no selection the page would leave unanswered; it says to try again instead. Wrong
window/origin traffic is ignored without traversing its payload. Unrelated window messages without the bridge marker are ignored. The page never chooses an agent, opens another port, evaluates a
selector, reads parent state, invokes a hub action or writes terminal bytes through this bridge.

## Cooperative extraction

The SDK generates structural hints such as `main > section:nth-of-type(2) > button:nth-of-type(1)`. It avoids arbitrary ID/class/
attribute values and URLs, which can contain secrets. A selector is a hint for human/agent inspection, never an expression the
parent evaluates. Do not enter nested frames, objects/embeds or shadow roots in version 1; an otherwise selectable shadow host may
be described without traversing its internals.

Use a shared budget of 512 DOM visits/steps for visibility checks, selector ancestry/sibling walks and text extraction, with at most
64 ancestors and a text-subtree depth of 16. If eligibility cannot be established inside that budget, return unsupported; if only
the selector budget is exhausted, use `selector: null`. Do not scan unbounded siblings to compute `nth-of-type`.

Read bounded string prefixes before UTF-8 encoding, including one enormous text node, role/tag values and pathname. Length checks
must precede regex/encoding/serialization of an arbitrary page string. Stop at the text budget, mark truncation and keep UTF-8
boundaries. Hover does at most one rectangle update per animation frame and no text-tree extraction; extraction is only on selection.
Exclude script/style, form controls, password fields, editable subtrees, hidden/inert/ARIA-hidden descendants and
content with hidden computed ancestors. Read neither values nor `outerHTML`, scripts, storage or cookies. Use `location.pathname`
only; omit query/fragment. An unsupported target returns no selection data.

These are the cooperating SDK's extraction rules. A hostile page can place a secret or an instruction into an allowed label. The
parent validates and visibly escapes/rejects controls, bidi and invisible text under the existing display rules, but cannot prove
the data's source or absence of secrets. It labels the exact retained data as untrusted and lets the person omit the text.

## Interaction, lifecycle and resource limits

The outline is a pointer-events-none overlay inside the page, using system/theme-aware highlighting, with no user-facing text.
Selection captures the click through its full click handler and suppresses ordinary app activation; do not remove the guard on
pointer-up and then let the following click activate the app. A prior or hostile app capture handler cannot be undone. This is a
cooperative development tool, not a way to control an adversarial page.

Escape cancels. Tab keeps normal focus navigation; Enter/Space can select the focused eligible element while suppressing ordinary
activation. Do not capture composing input, normal typing, modified app shortcuts or text/form values. Picking restores ordinary
interaction immediately and stops click capture, hover work and the selection timer. The selected session retains only a lifecycle
channel/history hooks while its reviewed context exists, so later SPA navigation still emits `ended` and invalidates the context.
It accepts no further selection results. Clearing/replacing context or disposing the parent closes that channel and its hooks.
Full disposal removes all listeners/overlay and closes ports. The page remains usable when the SDK is absent.

The parent invalidates synchronously on iframe `load`, changing app, path/reload, closing/expiry/sign-out/ownership loss, unmount,
hidden pane or frame-size change. `WindowProxy` survives document navigation, so comparing only `contentWindow` is insufficient.
The controller checks current refs/generation before every result, including one queued before React effect cleanup.

The SDK ends on `pagehide`, `popstate`, `hashchange` and successful `history.pushState`/`replaceState`; do not follow a new document
or SPA location automatically. Restore a wrapped history method only when it is still this installation's wrapper; disposal must
also make any wrapper captured by another script inert. The parent cannot independently prove a hostile page's SPA state.

Navigation clears selected page context but may retain the person's editable instruction as a visibly stale draft. Another explicit
Select is needed. No continuous DOM scan, network connection or background timer remains after a session ends.

Escape in the review clears the selection and active instruction. Only the last nonblank instruction dismissed this way stays
available as read-only text to copy or forget in this review session. A new selection never inserts it. Cancel discards the
active instruction without saving a copy. Neither action changes the identity of an existing delivery receipt.

A switch between wide and phone views keeps that instruction and any delivery receipt in the same signed-in window and Preview
launch context. The new view starts without page context or a chosen destination. An explicit delivery check uses the original
input identity. A changed sign-in, device, role, project filter or launch context starts a fresh review session. A selected project
remains selected while its agent list is temporarily empty.

## Parent review and delivery

Selection summary, editable instruction, explicit destination and exact assembled context are outside the iframe. A port does not
identify a project or agent. The parent supplies its own measured frame dimensions and known source identity separately from page
hints. A destination run is frozen for review, not silently replaced when it restarts. Copy uses the same reviewed representation
as Send and the existing clipboard offer rules.

When selection is unsupported, the parent offers the development-only setup and shows its exact origin. The selected label summary
is bounded, visibly escaped and hidden when the person omits the page text.

Until `agent.prompt.bound.v1` and a valid target run are available, offer Copy only with the reason. No legacy `AgentPrompt`,
`TerminalInput`, plugin draft or other fallback sends page content. Selection messages alone trigger no clipboard or agent action.

## Required fixtures and checks

- Correct real cross-origin bootstrap, wrong source/origin/configured parent, sibling/nested frames and top-level installation.
- Stale session/document/generation, reload of the same origin, duplicate result, every bound (including multibyte), malformed and
  flooding input, and refused unexpected ports.
- Document/SPA navigation, HMR/disposal, resize, hiding, expiry and queued late results; keep only the person's stale instruction.
- Cooperative extraction exclusions tested separately from hostile labels with false provenance; no attribute/form/storage reads.
- Normal links/buttons do not activate during cooperative selection; Escape/Tab/Enter/Space/IME and cleanup behave as described.
- Unsupported app, exact reviewed/omitted context, keyboard focus, light/dark and wide/narrow screens.
- Bridge traffic can never invoke an agent, terminal, credential, clipboard or network action.

The inspector is optional; the ordinary preview isolation, opener-only entry, cookie partition and signed port-open checks remain.

## Enable it in a development entry point

Keep the inspector files together under `packages/preview-inspector/`. A development entry point can load them before mounting the
app. For example, with Vite:

```js
if (import.meta.env.DEV) {
  const { installPreviewInspector } = await import('./preview-inspector/inspector.mjs');
  const dispose = installPreviewInspector({ parentOrigin: 'https://localhost:7443' });
  import.meta.hot?.dispose(dispose);
}
```

Set `parentOrigin` to the actual origin of the window that hosts the preview. The guard keeps the inspector out of the application's
production bundle. Open the app in Preview, choose **Select an element**, then pick an element in the frame. Review the exact feedback
outside the frame, omit the page's text if needed, and use **Copy feedback** to copy what is shown.

When the hub and the destination machine support run-bound feedback, choose a running agent in the review and use **Send to agent**.
The window keeps the selected run fixed while you review. If the run changes, choose a destination again. A queued receipt means the
machine is holding the feedback. Use **Check delivery** to get its current status. Delivered feedback becomes part of the agent's
conversation. Copy remains available when the current preview can be reviewed and agent delivery is unavailable.
