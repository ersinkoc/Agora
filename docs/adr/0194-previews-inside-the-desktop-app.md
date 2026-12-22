# 0194. Previews inside the desktop app: a loopback mirror for each open forward
Status: Accepted 2026-12-19 (the maintainer, about 10:30, relayed by agent-224: "önerilerine evet"), as proposed: option A, C a later measurement, D the fallback, mirror ports hub port +1…+64, the entry cookie's `Secure` dropped for a loopback Host only per system where measured
Date: 2026-12-19
Task: t-10892

Proposed by ersins-macbook-air/agent-14 for the project leader (agent-224). The direction is the maintainer's: on 2026-12-19 (about 05:15,
relayed by agent-224) the maintainer said yes to previews inside the desktop app, with element selection that sends a targeted prompt as
the web window does. That is option (b) of [ADR-0048](0048-desktop-app-is-a-thin-tauri-shell.md) Amendment B ("previews inside the app
wait until people ask for them") and the "separate desktop decision" of [ADR-0152](0152-select-a-preview-element-and-send-feedback-to-an-agent.md).
This ADR is the design that decision asked for. It was **Proposed** until the maintainer accepted it on 2026-12-19 (see Status); the measurements below still come before any claim
that a system is supported.

It builds on ADR-0088 and its Amendment A (previews through the hub, one origin per forward), ADR-0048 (the app is a thin shell around
a loopback tunnel that trusts only the CA the person confirmed), ADR-0020, ADR-0022 and ADR-0152. It touches the threat model (T22,
T27, T48, T55, T71, T78): it adds loopback listeners to the app and a shell command to the hub's page.

## Context

- The app's window loads the hub's page from `http://127.0.0.1:<T>/`, `T` being the tunnel's port (`agora-desktop-tunnel`). The tunnel
  carries each connection to the hub over TLS that trusts **only** the confirmed CA, reads the head of a connection's first request to
  check that its `Host` is the tunnel's own (DNS rebinding, T27) and otherwise copies bytes.
- A preview (ADR-0088 Amendment A) is a page on the hub's own host at one port of a small pool next to the hub's (`--preview-ports`,
  default the 16 after the hub's). The window asks `POST /api/preview/enter` for a single-use ticket and loads
  `https://<hub host>:<pool port>/.agora-preview/enter?t=…` in a sandboxed frame. The hub requires the request's `Host` to name the hub's
  own port, so every entry from the app answers `preview.unavailable` / `no_origin` (ADR-0048 Amendment B, t-395). The hub page's
  `frame-src` allows only those `https://<hub host>:<pool port>` origins, so the pane also has nowhere to frame.
- The app's webview trusts the system's store, not the hub's CA, so even with a frame source it could not load `https://<hub>:<pool
  port>`. `nav.rs` also refuses any navigation that is not the tunnel's page or the shell's own screen, and on Windows the webview does
  not ask about a frame's navigation at all (`nav.rs` header).
- Today the app's Preview pane says previews open in the person's browser (Amendment B decision 2).

## Options

**A. A loopback mirror for each open forward (recommended).** The shell opens, on `127.0.0.1`, one more listener for each forward the
person enters. It is the tunnel's own mechanism pointed at one preview port: each connection is carried to `<hub host>:<pool port>`
over the same pinned TLS, with the same head check. The frame loads `http://127.0.0.1:<M>/.agora-preview/enter?t=…`, `M` being that
mirror's port. Each forward stays its own origin (a different port), as ADR-0088 needs; the webview never has to trust the hub's CA;
the hub's rules (ticket, token, head rewrite, cookie partition) are unchanged and still run on the hub.

**B. One door with a path per forward** (`/m/<forward>/…` on the tunnel). One origin for every preview and for the hub's page: a
previewed page could read the window's storage. Rejected by ADR-0088 decision 5.

**C. One mirror port, a host name per forward** (`<tag>.localhost:<port>`). It would also give each forward its own cookie jar, but
whether the system resolver and the webview map every `*.localhost` name to the loopback differs by system (not all do). A candidate
to measure, not the default.

**D. The person's browser, as today.** Still the fallback for an app built before this and for a system whose measurements fail.

## Decision (proposed)

1. **Mirrors.** `agora-desktop-tunnel` gains `mirror(hub, ca_pem, hub_port_of_forward) -> Mirror`, built on the tunnel's `connector`,
   `dial` and `read_head`, with these differences: it listens on a free loopback port chosen by the shell (exclusive bind, as the
   tunnel's, T27); the head check requires `Host` to be **this mirror's** `127.0.0.1:<M>` or `localhost:<M>`, and an `Origin`, when there
   is one (a WebSocket upgrade, a form post), to name this mirror's own origin; it dials the hub's host (taken from `hub.json`, never from
   the page) at the one port it was opened for. A mirror closes with the tunnel, when the hub is forgotten, when its forward ends, when
   the page asks, after 8 hours at most (the forward's own cap is 24) and with the app. Connections are limited per mirror and in all
   (a mirror's page load makes many; they must not use the slots the hub's page needs, so the limit is separate from the tunnel's
   `MAX_CONNECTIONS`): at most 16 mirrors and 64 connections for all of them. Preview bytes use no other path to the hub, and the hub's
   existing budgets and priority (ADR-0022) still hold on the link; the mirror itself only copies.
2. **Two shell commands for the hub's page**, in `capabilities/hub-page.json` like `open_hub_in_browser`, with the same checks (main
   window only, the page at the current tunnel's own port, not in safe mode, rate limited, and a stable code on refusal):
   `preview_mirror_open(port) -> { origin }` and `preview_mirror_close(origin)`. The page names only the hub's **preview port**; the
   host is the remembered hub's. The shell refuses a port that is the hub's own, 0, or outside `hub port + 1 … hub port + 64` (the pool
   is a range after the hub's own; a wider pool is a later decision), and answers an existing mirror for the same port rather than a
   second one. A hub that is compromised (T55) can therefore make the shell open a listener that carries bytes to another port of the
   hub's own host, behind a TLS handshake that needs the confirmed CA: nothing it could not already ask of the tunnel.
3. **The hub's side.** `POST /api/preview/enter` takes an optional JSON field `mirrored: true` (an addition to the request, no existing
   field changes). With it the hub skips the check that the window reached the hub's own port (that check says "this window can reach the
   pool's ports itself", which a mirrored window need not) and keeps every other check: previews on, a free port in the pool, the opener
   only, the screen password. It answers as before (`port`, `ticket`). The window's `frame-src` (the hub's page CSP) adds
   `http://127.0.0.1:*` **only** for a page requested with a loopback `Host` whose port is not the hub's own, which is how a page
   through a mirrored tunnel is asked for; the wildcard port is the CSP's only form for ports the hub cannot know. The cookie the hub sets on
   entry is `Secure` today: whether each webview stores a `Secure` cookie from `http://127.0.0.1` is a measurement (below); if one does
   not, the hub drops `Secure` for a request whose `Host` is a loopback address (such a `Host` reaches a TLS listener only through a
   mirror; the cookie stays `HttpOnly`, `SameSite=Strict`, host-only). No other hub rule changes: the ticket, the token, the head rewrite
   and the cookie partition are the same, so one forward still cannot read another's cookies or the window's.
4. **`nav.rs`.** `decide` and `place` take the open mirrors' origins (`http://127.0.0.1:<M>`, exact) as places the window may load
   in a frame. The window itself still goes only to the tunnel's page and the shell's screen: where the webview says whether a
   navigation is a frame's (WKWebView and WebKitGTK do; WebView2's frame navigation hook is a measurement), a mirror origin is allowed only
   as a frame; where it does not say, the sandbox is what keeps the frame in place (the hub page sets `sandbox` without
   `allow-top-navigation`, so a previewed page cannot navigate the window, and a popup stays sandboxed and goes to the person's browser
   through the existing new-window rule, where it is refused for lack of a cookie). A link from the preview that leaves it is not followed
   in the app.
5. **Isolation from the app.** A previewed page runs on `http://127.0.0.1:<M>`, a different origin from the hub's page
   (`http://127.0.0.1:<T>`) and from every other mirror: it cannot read their `localStorage`, IndexedDB or service workers, and the
   hub's page keeps its session there (the hub sets no cookie of its own). It never receives a command: the grant for the hub's page is
   the exact pattern `nav::page_pattern(T)`, so a mirror's address is denied, and a test shows it (the existing grant tests gain a mirror).
   Cookies ignore the port, so the previewed pages and the hub's page share one jar on `127.0.0.1`: the hub already partitions the
   previews' cookies and removes `agora_preview_*` from what it passes on, and the hub's page sends none the previews could use. What the
   shared jar adds is that the previewed pages' (renamed) cookies travel to the hub's own listener on the app page's requests, where the hub
   already saw them when it renamed them. The tunnel gains a check for the one thing a mirror's page could try against it: a request to
   `127.0.0.1:<T>` from a mirror's page is `Sec-Fetch-Site: same-site`, so the tunnel refuses a first request whose `Sec-Fetch-Site` is
   `same-site` or `cross-site` (a navigation the person makes sends `none`; the app's own requests `same-origin`), beside the `Origin`
   check that already refuses a cross-origin request carrying one. Where a webview sends no `Sec-Fetch-Site` (an older WebKitGTK) the
   `Origin` check is all there is, and the measurement says whether that is enough there (a no-cors `GET` carries no `Origin`; the hub's
   interface answers no unauthenticated `GET` with anything but what a page of the hub's own would show, and the request has no bearer
   token).
6. **The node never forwards a preview to a mirror.** Each mirror's port is recorded in `<home>/desktop/tunnels/<port>` like the
   tunnel's (ADR-0088: inside the app a page's requests are addressed to the listener itself and would pass its address check), and
   removed with it.
7. **The window.** The pane (`PreviewPane.tsx`) stops showing the "opens in your browser" text when the shell answers `preview_mirror_open`
   (an older app has no such command and keeps the text and the button). It asks the hub with `mirrored: true`, asks the shell for the
   mirror of the returned port, and frames `origin + /.agora-preview/enter?t=…`. Everything else in the pane is the web's: sizes, reload,
   the address limited to the forward, the end time, closing. The element selection bridge (ADR-0152) checks `event.source` is that frame's
   window and `event.origin` is the pane's current frame origin, which in the app is the mirror's; the message is the same, the destination
   agent the same, and no new command carries it. The page's report stays untrusted data (ADR-0095).
8. **Per system.** The webview's work for each system is the measurements' subject; the design assumes the following until they say
   otherwise, and a system that fails one keeps option D (the browser) and says so in the pane:
   - WKWebView (macOS): loopback `http` frames, the shell's frame navigation hook, `Secure` cookies from `http://127.0.0.1`
     (WebKit stores them from a loopback address only in recent versions), same-site frames not blocked by tracking prevention.
   - WebView2 (Windows): the frame navigation hook (`nav.rs` says it asks only for the main frame, so the CSP and the sandbox carry the
     containment there), loopback `http` frames, `Secure` cookies from loopback (Chromium stores them), the loopback exemption for
     the system's network isolation of Store apps (none for an unpackaged app).
   - WebKitGTK (Linux): the frame hook, `Secure` cookies from loopback in the cookie jar library in use, `Sec-Fetch-*` headers
     (older builds send none), the display the e2e needs.

## Measurements to take before this is accepted for a system

For each of macOS (WKWebView), Windows (WebView2) and Linux (WebKitGTK), on a real hub and node, with the previewed app a dev server
with hot reload:

1. A page's first load, and a reload, through a mirror against the same page through the hub's own port in a browser on the same machine
   (first byte, load event, and the 95th percentile of 50 reloads); the tunnel's and the mirror's CPU and memory with 8 forwards open.
2. Hot reload's WebSocket through a mirror: the time from a file save on the node to the page's update, against the browser's.
3. A keystroke in a terminal pane while a mirrored page loads a large asset over a slow link (the ADR-0193 shaped link): the keystroke's
   delay must not move beyond ADR-0022's budget.
4. Cookie behaviour: the entry cookie is stored (with and without `Secure`), a previewed app's `Set-Cookie` round-trips with its
   renamed prefix, two forwards do not see each other's, and the hub's page request carries none the hub would trust.
5. Escapes, each from a previewed page (a page of the agent's own writing, as a test in `crates/agora-desktop-tunnel` and an e2e in the
   app): read the hub page's `localStorage` and cookies; `fetch` and a form post to `127.0.0.1:<T>` and to the other mirrors; a no-cors
   `GET`; DNS rebinding to a mirror (a name pointed at 127.0.0.1); call a shell command with the page's own `__TAURI_INTERNALS__`;
   navigate the window or open a window on any address; `postMessage` to the parent with a forged selection report. All must fail or be
   inert, and each failing one is a finding.
6. Whether the webview reports a frame's navigation (the nav hook) and sends `Sec-Fetch-Site` and `Origin` as assumed, on each system.

## Build order (slices, each with its own review and gate)

1. The hub: `mirrored` on enter, the CSP's loopback `frame-src`, the cookie's `Secure` rule if the measurement needs it, tests, the hub
   spec (`docs/specs/preview.md`).
2. The tunnel crate: mirrors, their checks, limits and records, the `Sec-Fetch-Site` check on the tunnel, with the escape tests.
3. The shell: the two commands, the capability, `nav.rs`, the grant tests.
4. The window: the pane's desktop branch, the selection bridge's origin, tests (vitest) and the app e2e on each system.
5. Docs and threat model rows (a mirror, a previewed page against the app), ADR-0048 Amendment (the desktop shows previews), the user
   guide and `docs/ux`, the changelog.

Slices 1 and 2 need no app; 3 and 4 need the app on each system (the Mac does macOS here; Windows and Linux are other machines'). The
measurements above run before slice 4 claims a system.

## Consequences

- The person sees previews, and selects elements, in the app, with no second sign-in, as a web window does. The browser fallback stays
  for an older app and for a system that fails a measurement.
- The app gains up to 16 loopback listeners while previews are entered, and its page gets two commands. A compromised hub gains the
  ability to open a mirror to another port of its own host, behind the pinned TLS, and to show a page of its own choosing in the
  frame, which it could already do on its own page (T55).
- Cookies on `127.0.0.1` are shared between the hub's page and the previewed pages in the app's webview. The hub's partition and strip,
  and the tunnel's `Sec-Fetch-Site` and `Origin` checks, are what keep that harmless; the measurements test it.
- A preview's `Host` seen by the previewed program is unchanged (the hub rewrites it to `localhost:<its port>`).
- Mirrors do not make the node trust a loopback peer more: they reach the hub's preview ports, which check a token, and never the hub's
  own port.

## Open questions for the maintainer

1. Option A (mirrors), with C (a name per forward) kept as a later measurement, and D as the fallback? (Proposed: yes.)
2. The preview ports allowed to a mirror: `hub port + 1 … + 64`, which covers the default pool of 16 and a pool the person widened a
   little. A hub with its pool somewhere else gets no previews in the app until a later decision. (Proposed: yes.)
3. The hub's dropping `Secure` on the entry cookie for a loopback `Host`, only if a system's measurement needs it. (Proposed: yes, per
   system and with the finding in this ADR.)

## Build notes

- **Slice 1 (the hub, t-11003): the frame-ancestors policy needed the same wildcard.** The design named the page's `frame-src` and the
  entry's `mirrored` field, but a preview's final answer also carries `frame-ancestors 'self' https://<host>:<hub port>` (ADR-0088
  Amendment A), built from the request's `Host`. Through a mirror that `Host` is `127.0.0.1:<mirror>`, and the framing page is the app's
  on `http://127.0.0.1:<tunnel>`, which that policy refuses. A request whose `Host` names a loopback address now adds `http://127.0.0.1:*`
  to the answer's `frame-ancestors`, beside the hub's own origin. Effect: any page on a loopback port of the machine, inside a webview that
  holds the preview's cookie, may frame it; the cookie is host-only on the mirror's origin and comes only from the entry ticket the app
  asked for, so no other program's page holds one. Measurement 5 (escapes) takes a framing attempt from another loopback origin.
- **Slice 1 read (agent-249), S1: the webview's cookie jar is shared by every loopback port, so the entry credential stays out of it.**
  Cookies ignore ports (RFC 6265): a host-only cookie on `127.0.0.1` is sent to every port of it, and with `SameSite=Strict` a fetch from one
  mirror's page to another loopback port is same-site. A preview cookie `agora_preview_<pool port>` set by mirror A would reach any other
  server on a loopback port that a previewed page makes the webview call (an agent's own dev server, say), and holds a token that mirror
  A's relay accepts from anyone who can reach it. Decision, which changes point 2 and removes the Secure question of point 3 and
  measurement 4's first half:
  - `preview_mirror_open(port, ticket)` takes the entry ticket the hub gave (`/api/preview/enter`). The **shell** makes the entry request
    itself, over the same pinned TLS (`GET /.agora-preview/enter?t=<ticket>` on the pool's port), reads the `agora_preview_<port>` token from
    its `Set-Cookie`, and keeps it in the mirror's memory only. The page frames `origin + /`, with no entry URL and no cookie.
  - The mirror reads each request's head (at most 16 KiB, as the hub does), removes every `agora_preview_*` cookie the webview sent and adds
    its own, then relays the rest of the connection as bytes (a WebSocket upgrade included). The hub answers every final response with
    `Connection: close`, so a connection carries one request; the hub sets the entry cookie only on the entry request, so the answers need no
    rewriting. The webview therefore never stores an `agora_preview_*` cookie, and a page of another loopback port has none to receive.
  - What stays in the jar are the previewed app's own cookies, renamed into the forward's partition (`p<port>-<tag>_name`); a page on another
    loopback port may receive those, as any local dev server's cookies are shared across `localhost` ports. Measurement 4 gains "a page of
    another loopback port receives no `agora_preview_*` cookie" and measurement 5 the same as an escape test.
  - Slice 2's tunnel crate therefore carries the entry request and the head rewrite; slice 3's command takes the ticket.
- **Slice 2 (the tunnel crate, t-11016).** `agora_desktop_tunnel::mirror(hub, ca, preview_port, ticket)` and `Mirror::renew(ticket)`; limits
  `MIRROR_CONNECTIONS` 64 a mirror, `MAX_MIRRORS` 16 (counted by the shell), `MIRROR_LIFETIME` 8 h; the preview's port must be one of the 64
  after the hub's own. The mirror answers only a request addressed to itself (`Host`, and an `Origin` when present, as the tunnel's
  DNS-rebinding check) and refuses `Sec-Fetch-Site` other than none and same-origin except a GET navigation into a frame or a document (the
  hub's own rule for a preview's port); the **tunnel** gained the check ADR point 5 names (`same-site` and `cross-site` refused on its first
  request). Cost: one head's rewrite and checks 1.7 µs (a 463-byte head, release, the Mac). What the credential-holding mirror trades: any
  program on this machine that connects to a mirror's loopback port is served the preview with the token added, where before it needed the
  token from the webview's cookie store. That is the tunnel's own model (a local program reaches the hub's page through it, threat model
  T22 and T27: the loopback bind is exclusive, and a machine's local users are inside the trust boundary), and a mirror lives only while the
  window shows the preview.
- **Slice 2 read (agent-249), notes.**
  - N1: the tunnel's `Sec-Fetch-Site` check, like its `Host` check, covers a connection's **first** request only, and a webview pools keep-alive
    connections by host and port, not by the page that opened them. A page on a mirror could therefore ride a connection the app's page
    opened. This is harmless while the hub's own port carries no cookie credential (the bearer lives in the app's script): **the check relies on
    that**, and a cookie on the hub's port would reopen it (recorded in T22). The thorough fix, a check of every request head, would turn the
    tunnel from a pipe into a parser.
  - N2: one request per connection is the hub's promise (`Connection: close`); a further request on a mirror's connection goes on without the
    credential and fails closed (a test pins it).
  - N3: a webview that sends no `Sec-Fetch-Site` (an old one) sends a no-cors `GET` with no `Origin`, which passes both checks, so a page there
    could make a credentialed side-effect `GET` to the previewed server. Measurement 5 notes which systems send the header.
- **Slice 3 (the shell, t-11016).** Two hub-page commands in `HUB_PAGE_COMMANDS` (granted to the tunnel's page only, as the others):
  `preview_mirror_open(port, ticket) -> u16` (the mirror's loopback port; stable codes `refused`, `limit`, `port`, `ticket`, `entry`) and
  `preview_mirror_close(port)`. Both come only from the main window's page while it is the current tunnel's; the hub and CA are the remembered
  ones (`hub.json`), never the page's. An open for a pool port that already has a mirror closes that one first; 16 mirrors at most;
  a new connection or `forget` closes them all; each is recorded in `<home>/desktop/tunnels/` as the tunnel is. `nav.rs`: `mirror_page`
  makes `http://127.0.0.1:<an open mirror's port>` a place for the window's navigation rule (it asks about frames too on macOS and
  Linux); the window's own frame is sandboxed without top navigation, so a mirror never becomes the window's page. Tests: the grant test
  (the commands refused from a frame page, another port and the shell's own screen, and `refused` from the tunnel's page with no tunnel), the
  capability test, and `nav::mirror_page`'s cases. Not tested here: a full open through a real hub (the page-side slice 4's app e2e does that).
  Slice 3 read (agent-249): GO. Allowing any open mirror's port in the navigation rule is accepted: a mirror that became the top page would get no
  shell command (the grant is tied to the tunnel's port). Slice 4 carries the rest: the preview iframe's `sandbox` stays without
  `allow-top-navigation`, `allow-top-navigation-by-user-activation` and `allow-popups-to-escape-sandbox`, and the app e2e asserts that a preview
  page's `window.top.location = …` and a `target=_top` link leave the window on the tunnel; the page closes its mirrors when it unloads (a reload
  does not close them: they last until reopened, cleared or 8 h).
- **Slice 4 (the window, t-11040).** `PreviewPane` inside the app: `POST /api/preview/enter` with `mirrored: true`, then `preview_mirror_open(port,
  ticket)`, and the frame goes to `http://127.0.0.1:<mirror>/` (a typed path stays on the mirror); the page closes the mirror when the frame
  goes (another forward, the pane closing) and on `pagehide`. An app without the command, or one that refuses it, keeps the browser
  fallback (D); a mirror that failed with `limit`, `port`, `ticket` or `entry` says so and offers Retry. "Open in a new tab" is hidden in the
  app (a browser cannot enter a mirror). The frame's `sandbox` is unchanged and still without `allow-top-navigation`,
  `allow-top-navigation-by-user-activation` and `allow-popups-to-escape-sandbox` (a unit test pins it). The selection bridge's origin is the
  frame's own, so it is the mirror's. `scripts/e2e-preview-mirror.mjs` runs this in a real browser (Chrome and Playwright's WebKit) against a real
  hub and node, with `crates/agora-desktop-tunnel/examples/mirror_harness.rs` standing in for the shell: the page loads at the tunnel's address
  with Tauri's `invoke` shim answering the two commands. It asserts: the preview is drawn through the mirror; the frame's address has no
  ticket; **no `agora_preview_*` cookie in the browser's jar and none on a request the preview page makes to another loopback port**; the
  preview page's `window.top.location` and a `target=_top` link do not move the window (WebKit turns a blocked `_top` click into a popup,
  which the app sends to the person's browser; the window stays); a typed path loads; leaving the preview ends the mirror (nothing listens
  on its port). Red control: with `allow-top-navigation` added to the sandbox the window leaves the tunnel and the script fails. **Not yet
  measured:** the real WKWebView (macOS), WebView2 and WebKitGTK inside the Tauri shell; until each has its run, no system is claimed
  as supported (this slice's changelog line waits for the macOS run).
  Slice 4 read (agent-249): GO, push now. **Release gate:** the next release waits for the native macOS run (slice 4b: the real WKWebView with
  slices 1-4). The failure the browser fallback does not catch is a native webview that opens the mirror and then draws a blank or blocked
  frame (the page sees `ok`, so there is no Retry and no fallback); if 4b cannot make that release, it ships with the desktop branch turned off.
  Nit kept for later: a page restored from the back-forward cache keeps a frame pointing at a closed mirror (a `pageshow` with `persisted` could
  re-enter); unlikely in a Tauri webview.
- **Slice 4b (t-11083): the native macOS run passes (2026-12-19, ersins-macbook-air, agent-14).** The real Tauri debug bundle (WKWebView) against a
  scratch hub, node and a two-page preview server, with demo data: connect, sign in, open a manual port, and the pane frames
  `http://127.0.0.1:<mirror>/` with no ticket in the address; the page draws (light and dark screenshots) and a typed `/second` loads. A preview page's
  `fetch(credentials: "include")` to another loopback port arrives with no cookie; its `window.top.location = …` leaves the window on the
  tunnel (the spy never sees the request); Close ends the mirror (it answered 200, then refused). Not run natively: the refused-mirror
  fallback (vitest and the browser e2e cover it). **The macOS release gate is met.** WebKitGTK (agent-249, Linux) and WebView2 (Windows) have
  their own runs; until each passes, that system is not claimed as supported. Slice 5 (this commit): threat-model T160, ADR-0048
  Amendment I, the manual's preview row, the changelog line.

- **Fix found by the native runs (slice 2's `Sec-Fetch-Site` rule refused the window's own first load).** The shell's connect screen is
  `tauri://localhost`, another site, and moves the window to the tunnel with a top-level navigation that carries `Sec-Fetch-Site: cross-site`; the
  tunnel answered it `403`, so the window was an empty document until a reload (seen on macOS WKWebView and WebKitGTK; Chrome and Playwright's
  WebKit never saw it because the e2e starts on the tunnel). The tunnel's own entry now also takes a cross-site `GET` navigation into a
  document (the page that started it cannot read the answer); a mirror, frames, subresources, other methods and every same-site request
  from a preview page are still refused (a cross-site navigation reaches only the sign-in page: a session lives in the app's own storage for that origin). Unit test `the_connect_screens_navigation_loads_and_no_other_page_request_does`.
- **Per-system status (2026-12-19).** macOS WKWebView: slices 1-4 pass (agent-14), and after the tunnel fix above the window reaches the hub's page with no reload; a later macOS rerun stalled on the shell's "Connecting…" state in my scratch harness and was not completed (WebKitGTK's rerun on the same code did not show it, so I take it as the harness, unproven). Linux WebKitGTK 2.52: 11/11 on the fixed tunnel (agent-249, headless GNOME Shell, 2026-12-19): the hub loads, sign-in and device trust work, the frame comes from a mirror port with no ticket, the sandbox holds (`top.location` throws, a `_top` link reaches nothing), no `agora_preview_*` cookie on another loopback port, a typed path loads, Switch app closes the mirror. Windows WebView2 159.0.4402.55: 11/11 on the fixed tunnel, twice (agent-134, Windows 11 on WHITE, 2026-12-19, main 71384827e, t-11488): the real debug shell with a scratch identifier, driven over CDP (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port`, no input on the screen) against a scratch hub and node on loopback. The connect screen (`http://tauri.localhost/`) moves the window to the tunnel with no reload, so WebView2's cross-site navigation passes the tunnel's entry as fixed. Sign-in and device trust work. The shell's own `preview_mirror_open` frames `http://127.0.0.1:<mirror>/` with no ticket; the sandbox is `allow-scripts allow-forms allow-same-origin allow-popups`, and the dev server sees the frame's request as `Sec-Fetch-Site: same-site`, `Sec-Fetch-Dest: iframe`. The jar holds only the app's renamed cookie (`p<port>-…_appcookie`, round-tripped as `appcookie` to the app), no `agora_preview_*`, and none reaches another loopback port on a credentialed `fetch`. `top.location` throws a `SecurityError`, a `_top` link reaches nothing and asks the shell to open nothing, and the window stays on the tunnel. A typed path loads through the same mirror. Switch app closes the mirror (200, then refused). No page errors. Not run natively: the refused-mirror fallback and the measurements 1-3 (timing, hot reload, keystroke under load).
- **Fix found by t-6678 (2026-12-22): the tunnel's rule stopped every plugin panel in the app.** A plugin's frame is sandboxed (ADR-0114), so its
  origin is opaque and the webview sends its request for the frame's one script, `/plugin-frame.js`, as `Sec-Fetch-Site: cross-site`; the tunnel
  answered `403` from 0.3.88 on and the panel stayed empty (measured in macOS WKWebView; Linux and Windows not measured since the rule).
  The tunnel's entry now takes exactly `GET /plugin-frame.js HTTP/1.1` as a cross-site `no-cors` script. It does not pass the request on: it asks
  the hub itself, with only a `Host` and `Connection: close`, copies the answer, and throws away anything else that connection sends, so
  the exception never opens a connection that could carry a second, unchecked request (N1). The file is the same for everyone and names no
  person and no hub. Every other cross-site request, another spelling of the path included, is refused as before, and a mirror takes
  none. A frame that carried its script itself (`srcdoc` or a blob page) would inherit the window's own policy and need it loosened, which
  ADR-0114 Amendment A already decided against. Test `a_plugin_frames_loader_loads_and_its_connection_carries_nothing_else`.
