# 0152. Select a preview element and send feedback to an agent
Status: Accepted, option A, web first
Date: 2026-12-04

Accepted: 2026-12-04. The maintainer replied "devam et" to the explicit approval question naming ADR-0152/A, the development-app
selection integration and a web-first release. The concrete run-bound input schema still needs the explicit schema approval below;
the desktop-preview decision is separate. Options B and C are not accepted. The tool-discovery work uses the existing panel and
preview contracts and is independent of the inspector.

Origin: the maintainer finds Preview hard to discover under a pane's **... > Show** and wants both easier access and a better browser
workflow. Their chosen advanced feature is: select something on the page and tell an agent what to change.

Builds on ADR-0068 (panels and commands), ADR-0088 (isolated, opener-only previews), ADR-0020 (node policy), ADR-0095 (page-derived
content must remain data, as task text does), ADR-0041/0049 (routed actions and roles) and threat-model T55 (the window trusts its hub). It adds
a narrowly defined communication path from an untrusted preview page to the window; it does not give that page an agent action.

## The interaction to build

1. A visible **Tools** button lists the window's tools. **Preview** is also a labelled shortcut beside Terminal, Changes and Files.
   Opening it brings an existing Preview pane forward, or opens beside the current agent, preserving that agent's terminal.
2. **Choose app** first offers this device's open previews, then agent suggestions with their machine and port. Suggestions are reports,
   never a claim that the app is running and never opened automatically. **Enter another port** reveals the manual fields; the
   eight-hour default works without a duration decision. A selection made from an agent may preselect its machine, but a manual open
   without that context must ask which machine when several are available.
3. In an app that supports selection, **Select an element** temporarily changes clicks to selection. Escape or the same button leaves
   selection mode. The selected element gets a visible outline; the window, outside the page, shows which element was selected.
4. The person writes **What should change?**, sees the destination agent and the context that will be sent, and presses **Send to agent**.
   Selection alone sends nothing. The note stays editable and Cancel sends nothing. Sending a note does not approve any later edit or
   command the agent asks to run.
5. Feedback appears in that agent's conversation with its page context. Existing access checks and busy-agent behavior still apply.
   A target that closed, changed run or became inaccessible produces a refusal; the draft remains available to copy or choose another
   permitted target. It is never silently redirected to another agent.

These are interaction concepts, not screenshots of a feature already built. The page and agents in the images are sample content.

![Preview feedback concept, dark](../ux/screens/preview-feedback-concept-dark.png)
![Preview feedback concept, light](../ux/screens/preview-feedback-concept-light.png)

## Context and boundary

The current Preview pane is a sandboxed frame on a separate hub port. It can reload, change the path it requests, choose phone/tablet
widths and switch forwards. That separation prevents the window from reading the page's DOM. Adding a parent overlay alone gives
coordinates, not the identity of the element the person chose. Capturing the whole screen is not element selection either.

The current desktop shell cannot enter previews: its loopback tunnel's Host is refused as `no_origin`, and its frame navigation and
TLS trust do not permit the hub's preview origins. The separate desktop decision in [decisions](../backlog/decisions.md) still stands.
This proposal neither fixes it by weakening those checks nor passes a one-time entry ticket to a system opener.

## Capture options

**A. An app-side development inspector, explicitly enabled (recommended first).** A small, versioned script runs as part of the app's
development server. It highlights an element and reports a bounded description through a selection-only bridge to the window. It
has no hub API, signing key, agent input, terminal access or authority to open a forward. Ordinary previews work without the script;
the selection control says when this app does not support it. An explicit **Ask the agent to enable selection** may offer a reviewed,
ordinary user message to a chosen agent; no preview open silently changes a repository or installs a dependency. The agent's normal
approvals govern any setup it performs. The script must stay out of production builds.

Cost: one development integration per app, plus a small framework-independent script and optional development-server adapters. A
page can lie about any element: running a trusted script inside an untrusted page cannot make the page's report trustworthy.

**B. Rewrite preview HTML to inject the inspector.** A per-forward, owner-enabled inspector is added by the preview transport. It
works without an app integration for some HTML responses, but changes ADR-0088's rule that pages pass through without rewriting.
Compressed and streamed responses, response sizes, content lengths, CSP/nonces, integrity checks, redirects, service workers and hot
reload all need a separate bounded design. It adds response-body parsing to networking, with performance measurements and an
independent security review. Do not make this the first implementation.

**C. Drive a separate browser on the node.** A browser process can inspect DOM and take screenshots, but introduces browser runtime
ownership, installation, resource budgets and isolation, as well as a second browsing state that may differ from the visible frame.
Reserve it for a separately justified browser-testing feature.

Recommendation: A. Keep arbitrary apps viewable today; enable selection only where the development app cooperates. B or C needs a
later decision, rather than a silent fallback when A is unavailable.

## Proposed selection bridge

- The window enables one selection session only after its own **Select an element** gesture, for one current forward, frame and
  navigation generation. Changing the app, loading a new document, closing the preview, expiry or sign-out ends it and clears the
  selection. It never keeps selecting in a frame the person has left.
- Bootstrap is addressed to the exact expected preview origin and accepts only that frame's `event.source` and that origin. A fresh
  channel is bound to this session; no wildcard target, opaque `null` origin, other forward or embedded child frame is accepted.
  The channel's version and shape are checked. The bridge has only selection-mode and selection-result messages, never a generic
  RPC, evaluation request or fetch proxy. App navigation and nested cross-origin frames are unsupported at first.
- Trust is checked in both directions. The development inspector stays inert at top level or when embedded by any parent other than
  the explicitly configured window origin. It checks `event.source === window.parent` and that exact allowed parent origin before
  returning any page context or accepting a channel; a query parameter, arbitrary parent message or unverified referrer cannot set
  that allow-list. The app integration names the permitted development window origin, not a credential. The first implementation
  does not support a standalone preview tab inspecting itself. A compromised page may still lie to the allowed window.
- A page may report at most one candidate selection for each explicitly armed selection. The window replaces it only after another
  user selection gesture. Both well-formed and malformed traffic are rate-limited; an invalid, oversized or flooding channel is
  closed and selection is disabled with a reason. The preview itself need not lose its ordinary viewing capability.
- Sender identity does not prove a real click or a truthful selector. Every result remains untrusted page content. The page cannot
  choose the target agent, submit the note, approve a command, open a new port or cause a terminal keystroke.
- The payload is plain bounded data, never HTML: tag/role, an optional selector hint (at most 2 KiB), a short displayed label/text
  (at most 4 KiB), a rectangle and a document-path hint (at most 2 KiB). Total at most 16 KiB, finite numbers only, fixed known fields,
  no recursive DOM/object graph. The window supplies the forward/machine identity and measured frame size itself. A hint from the page
  cannot override those facts. The final schema and version are reviewed before implementation.
- No `outerHTML`, scripts, cookies, storage, form values, password fields, editable content, hidden descendants or full-page DOM.
  Visible-text extraction excludes form/editable subtrees. Query strings and fragments are omitted. Control, invisible and bidi
  characters are rejected or visibly escaped under the existing text rules; cut text is marked. Selectors are hints for the agent to
  inspect, never expressions Agora evaluates. Screenshot capture and source-file mapping are not part of this first implementation.

Those exclusions are the cooperative inspector's extraction contract, not something the cross-origin receiver can prove. A hostile
page can put a cookie, form value or other secret in an allowed label. The window can validate shape, limits and displayable text,
but cannot certify its provenance or absence of secrets. It shows the exact bounded context for review and sends it only on Send.

The bounds limit what the receiver retains and processes, not the browser's cost of delivering a hostile message. A preview page can
already consume its renderer's CPU and memory; same-process WebKit behavior remains a documented residual, as in threat-model T63.
No selection handshake removes the page's existing sandbox or CSP, changes cookie partitioning, or shares another preview's origin.

## What reaches the agent

- The destination is a running agent the person may prompt, explicitly shown before Send. If the Preview was opened from an agent,
  that agent may be preselected; a machine port alone does not establish a project or agent identity. A page's suggestion cannot choose
  an agent on behalf of the person. Record the target's node, agent and run while composing, and validate again when sending.
- The person sees the exact assembled message before Send: their editable instruction separately from a clearly labelled block of
  untrusted preview context. The context includes the bounded element description, the path hint, the frame size and the host-known
  source machine/forward; the person can omit the page's text. A stale selection says so and must be selected again after navigation.
- A client-only run recheck cannot make delivery conditional on the same run: today's `AgentPrompt` and `TerminalInput` have no
  expected-run field. Node-checked run binding is a prerequisite for Send, requiring an append-only, capability-negotiated input
  command designed and explicitly approved as schema before implementation. The node checks the target/run and ordinary prompt
  permission atomically before accepting the input; the new path never types arbitrary terminal bytes. Until supported, keep the
  reviewed note available to copy; do not silently fall back to an unbound send or claim a changed-run refusal is guaranteed.
  If a busy agent queues it, the queue retains that expected run and checks again at actual delivery; a run change cancels/refuses the
  queued note instead of delivering to the replacement run. A receipt distinguishes accepted-for-queue from delivered.
- Reuse ordinary agent-input plumbing only where it can preserve those checks. Page-derived text must not be sent as a system
  instruction or passed as shell input. The node verifies that the target run is an identified coding agent with supported prompt
  framing/readiness, never a Shell or unidentified terminal. Today's terminal `AgentPrompt` path writes raw text followed by Enter
  (`task_dispatch::type_prompt`); the browser's paste confirmation does not protect it. The new bound path therefore needs node-side
  safe prompt framing/readiness (using the verified manifest/adapter and suitable bracketed-paste path), and rejects unsafe controls
  before any bytes are written. If that cannot be guaranteed for a kind/run, offer Copy only. New structured fields require an
  append-only schema change and the maintainer's explicit approval; this proposal itself changes no schema.
- A hostile page can describe a misleading element or include prompt injection in its visible text. The data wrapper and the review
  make its provenance clear; they cannot guarantee the agent ignores it. The agent's existing confinement and approvals still apply.
- No new hub store of page text or screenshots. An audit records the actor, source forward and destination, never the selected text
  or comment. Ordinary agent conversation retention is unchanged and must be explained before sending the assembled note.

## Who may use it and the desktop case

First implementation: only the current Preview owner/opener and only where that person may prompt the destination. Preserve the
current owner-only opening gate (`usePreviews`, `ownsMachines`) and device-bound entry. A member/viewer does not gain access through
the new launcher; another device's forward stays non-enterable. The bridge cannot carry anything between two people's previews.

Implement in the web client first. If the pending desktop decision chooses opening previews in the system browser, the browser signs
in as its own device, opens its own forward and sends from that browser; no device key, session or preview ticket is exported. If the
maintainer instead wants the same flow inside the desktop app, the loopback mirrors/TLS/origin design needs its own accepted decision
and real-system measurements before this feature claims desktop support. Ordinary tool discovery can ship on every client meanwhile.

## Independent tool-discovery work (does not wait for this ADR)

Use the existing panel registry and ordinary `show`/tool actions, without changing panel kinds, saved-layout schema, roles or the
preview transport. Add a visible labelled **Tools** entry and a direct Preview shortcut. Complete the tab **+** and command palette
entries for Preview and other offered global panels; leave pane **Show** as an arrangement control. Reuse an existing pane instead of
duplicating it, and preserve the current agent. Keep preview listing lazy until first use; a global badge must not claim a complete
active-preview count before that read. On a phone, use a single full-screen Preview with Back, reached from labelled Tools, rather
than dispatching a desktop pane request. Keep disabled/unavailable capabilities explained instead of losing the tool's entry.

Scoped areas for the frontend owner: `apps/web/src/components/Console.tsx`, `HeaderLinks.tsx`, `PreviewPane.tsx`,
`apps/web/src/layout/{panels.ts,Workspace.tsx,requests.ts}`, `apps/web/src/keys/commands.ts`, `App.tsx`,
`apps/web/src/phone/Phone.tsx`, EN/TR web locales and the matching focused tests/styles. Do not touch the 3D Office implementation.
The new control names use the UI vocabulary. Screenshots cover dark/light themes, wide/narrow windows and keyboard focus.

## Build order

1. Option A and the permission/data boundaries are accepted. Decide the existing desktop question separately.
2. Specify the versioned app bridge and data envelope, including exactly what is rejected; add no agent/terminal authority to it.
   Propose the run-bound input schema and obtain explicit schema approval before any schema or delivery implementation.
3. Build the opt-in development inspector and selection UI with synthetic malicious app fixtures; no real accounts or credentials.
4. Add reviewed-note delivery through ordinary agent input, with current target/run and access rechecks; extend the threat model.
5. Verify the complete select, review, Send and agent-response workflow against a fake agent in both themes and on narrow screens.

Acceptance includes wrong source/origin/channel/generation; navigation or expiry during selection; a spoofed or stale selector;
oversized/flooding/malformed payloads; the cooperative inspector's form/hidden-content exclusions, separately from hostile labels
that falsely claim safe provenance; injection and control characters; another person/device's forward;
a target that closed or changed run; sending to a forbidden agent; selecting while the agent is busy; Escape/cancel; and retention of
the ordinary preview sandbox, cookie partition, terminal input priority and signed-open checks. Hot-path/networking changes require
benchmarks and independent review. No production code is part of this proposal.

## Decision record

The maintainer accepted A after being shown the interaction concept and its development-app setup trade-off. The selection-only,
opener-only bridge and reviewed feedback are the chosen direction. This acceptance does not choose HTML rewriting, a node-owned
browser, the separate desktop option, or an unspecified wire schema. The concrete run-bound delivery schema is the next approval gate.
