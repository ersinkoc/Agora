# Preview: an agent's local web server in the window (ADR-0088)

Status: the node keeps forwards and relays their connections, on its control socket and through its hub link. The messages, codes, frame kinds and signing
domain exist (`schema/agora/v1/preview.proto`, `docs/specs/protocol.md` "Preview"). A node answers `PreviewOpen`, `PreviewClose` and
`PreviewList`, checks every rule below, records `PreviewChanged`, and relays `PreviewConnect` on a dynamic stream of its control socket
(`crates/agora-node/src/preview.rs`, `preview_relay.rs`) and carries them through its hub link (`uplink_client.rs`). The node and hub
offer `preview.v1`. The hub routes the window's open, close and list commands, checks who may enter a preview and issues
`PreviewConnect` itself when a connection arrives on the preview's origin.

A local client that needs its other streams to stay responsive should open a separate control connection for each preview, as the hub does.
On Windows (t-12449, d206f6d7a, 40 runs per case), with one 256 KiB preview window in 16 KiB frames, a 32-byte reply on the same connection took 0.22 ms at p95 to reach a fast reader and 55.09 ms when the reader paused 2 ms after each 4 KiB read.

## What it is
A **forward** is a named, owner-approved path from the window to one port on the **loopback** of one node (`127.0.0.1` or `::1`), for a limited time. The window
shows the page in an isolated frame. Nothing else on the node's loopback becomes reachable.

## Messages
| Message | Carried as | Purpose |
| --- | --- | --- |
| `PreviewOpen` | command 102 | open a forward to `port` for `expires_seconds` (0 = 8 hours, at most 24 hours); signed through the hub |
| `PreviewClose` | command 103 | close one forward or, with `all`, every forward on the node |
| `PreviewList` | command 104 | open forwards of the node |
| `PreviewConnect` | command 105 on a dynamic stream | one relayed TCP connection to the forward's port |
| `PreviewSuggested` | event 80 | "my app is on port N", from an agent or the node (ADR-0088 Amendment B); a card with an Open button, never an open |
| `PreviewChanged` | event 81 | a forward opened or ended (indicator, audit: port only) |

## Rules the node enforces (never widened by the hub)
The node's own ports are read again at every open from where the binary writes them: the hub on this machine (`<home>/hub/listen`,
also any `--hub-dir`), the hub the node dials when its address is this machine or the node cannot tell (`<home>/link/url`), the
panel (`<home>/link/panel-port`), the desktop app's tunnels (`<home>/desktop/tunnels/<port>`, written by each running app and
removed when its tunnel closes: inside the app a page's requests are addressed to the tunnel itself and would pass its own check), and
any port that answers a TLS handshake with a certificate signed by a hub CA the node knows (`<home>/hub/ca.pem`, `<home>/link/ca.pem`)
or issued under a hub CA's name: that covers a hub under another home and a hub whose `listen` file was not written.
The probe starts the handshake, takes the certificate and closes; it trusts nothing and sends no data. The node itself listens on no TCP port (its control socket and the holder's are local sockets). A
hub on this machine trusts a peer on its loopback more than a remote one (proxy headers, ADR-0067's local exemptions), so a forward to
it would hand the window that trust; that is why those ports are refused even for the owner.

- Port 1..65535 on the node's loopback only: `127.0.0.1` or `::1`, tried in the order `localhost` resolves on that machine (development servers such as Vite and Node on Windows often listen only on `[::1]`); below 1024 only when the owner's policy names it (`preview.privileged_ports = 80, 443` in `<data>/policy`); never a port the owner's
  policy denies (`preview.denied_ports = 5432, 9000-9100`, ports and ranges, whoever asks); never one of the node's own ports (control,
  hub link, holder, any port it knows it owns): `preview.port_refused` with `reason` `invalid`, `privileged`, `node_port`, `denied` or `not_loopback` (the port answers on neither `127.0.0.1` nor `::1`).
  The two policy lines are read when the node starts; entries may be quoted. An entry the node does not understand is a line not
  understood (`agora doctor`; like any such line it also forbids launch options that skip permissions): in `preview.privileged_ports`
  (a port of 1024 or more, a word) it adds nothing, and in `preview.denied_ports` (a range that runs downwards, ports without commas,
  a word) it denies every port, as does a policy file the node cannot read: a typo never leaves open a port the owner meant to deny.
  A denied port is refused before the node contacts it at all. The hub cannot set either.
- **The node's own suggestions (ADR-0088 Amendment B).** While agents run, the node looks every 5 s for the TCP ports a process
  in an agent's own process tree listens on, at `127.0.0.1`, `::1` or every address. A plain terminal (`shell`) counts as an agent.
  A port newly held is raised as `PreviewSuggested { agent_id, port, note: "" }` for that agent once it still listens, held by the
  same process through the same socket, at the next look (t-12092, t-12344): a server that lives shorter than the wait between two
  looks, such as one a test starts and stops, is neither connected to nor suggested, even when its process opens the same port
  again before the next look, and a real server's card comes one look later. The socket is its inode on Linux, its creation time
  on Windows (about 16 ms a tick, so a port opened again within one tick looks the same) and the kernel's socket on macOS (which
  may give a later socket a freed one's number). A test server that lives longer than a look (about 5 s) is still connected to once
  and suggested, within the limit of 10 ports an hour per agent; a test that accepts a fixed number of connections there still
  needs to match its client's request (the node's checks connect too), as the node's notifier and `deliver` tests do. It goes
  through the same limits as `preview_suggest` and goes only after it passed the checks above (a refused port is never suggested,
  nor one already forwarded).
  Those checks connect to the port by themselves: a TCP connect and a TLS ClientHello, never an HTTP request. A listener whose process
  is in more than one agent's tree is not suggested. It is said once while it keeps listening, and what the node remembered goes
  with the agent. When a port the node itself suggested stops listening while its agent still runs, the node says
  `PreviewSuggestionGone { agent_id, port }` once (capability `preview.suggest_gone.v1`; never for a port an agent raised with
  `preview_suggest`, and not when the agent ends, whose cards a window drops itself; a port that stops, listens again and stops again
  is withdrawn each time, bounded by the suggestion limits). A round that found nothing new and took over 5 ms doubles the wait, up to 60 s. `preview.notice_ports = off` in
  the policy turns it off (default `on`; read when the node starts, like the other preview keys); `preview_suggest` still works. Linux reads the kernel's socket diagnostics
  (`/proc/net/tcp{,6}` as the fallback); macOS walks the agents' processes' descriptors every round (`proc_pidinfo`, `proc_pidfdinfo`: about 0.05 ms for eight processes of 150 open files each); Windows reads the system's TCP listener table once a round (`GetExtendedTcpTable`, each socket's owner and creation time, IPv4 and IPv6), and a new (pid, port) pair is an agent's only when its pid is in the agents' trees read that round and the process started no later than the socket was made (about 0.3 ms a round on Windows 11 with 101 listening sockets).
- At most 8 open forwards per node (`preview.limit`). Expiry default 28800 s, cap 86400 s. A forward ends at expiry, when closed, or
  when the node restarts; it is never restored (`preview.expired`, `preview.unknown`).
- Through the hub, `PreviewClose` and `PreviewList` need no signature, whoever opened the forward: closing only removes access, and the
  list shows what `PreviewChanged` already says.
- The hub address in `link/url` is resolved at each open (only to tell whether it is this machine); a slow resolver delays the open,
  never anything else.
- The forward's `creator` is the device that signed the open, or `owner` for an open on the control socket.
- A device the owner limited to some projects (`device.<id>.projects`, ADR-0049) opens no preview: a forward reaches the machine's
  loopback, not a project (`auth.forbidden {action: preview}`).
- A node that cannot check signatures (no grants) opens nothing for the hub (`node.policy_denied {rule: preview.authorization}`), and a
  grant never stands in for the signature.
- Through the hub, an open needs a device signature over `preview-action-v1` (protocol.md: length-prefixed fields, a single-use nonce kept until its expiry, at most 5 minutes ahead), verified by the node, never by the hub. A suggestion never opens anything.
- `PreviewClose` with `all` and a `forward_id`, or with neither, is `protocol.invalid_message {field: forward_id}`.
- Stream budgets: `max_chunk_bytes` 16384 and `window_bytes` 262144 of credit per direction. The rate counts both directions on
  one connection each second. The total counts both directions on all connections over the forward's lifetime. Both default to
  zero (unlimited). With a rate set, a reply chunk that fits a fresh second can wait for it. A chunk from the window that would
  exceed the rate, a reply chunk larger than the rate, or either direction exceeding the total ends the connection with `BUDGET`.
- Forward ids are `fwd-` and 128 random bits in hex: nobody finds one by counting; it is known only where the forward is listed or
  announced. Until the hub step (3) decides who may connect, a routed `PreviewConnect` is authorised by the hub alone (the node checks
  that the forward is open and its port still allowed), and the connection can send anything to the program, a `POST` included.
- Connections: one per `PreviewConnect`, to the forward's port on `127.0.0.1` or `::1` only, whatever the bytes name. Each costs about
  five threads on the node (two for the relay, two for the hub link's bridge, one for its control connection). At most 32 at a
  time per forward and 64 for the node; one more is answered `ok` and ended at once with `BUDGET` (it never reaches the program). At
  every connect the node's own ports are checked again (a hub's certificate at most every 5 s): a forward whose port became one of them
  ends with `POLICY`. Closing, expiry and the node's stop end the live connections with `CLOSED`, `EXPIRED` and `NODE_STOPPED`.
- Priority on the hub link: preview frames wait in one 16-frame queue sent only while no answer and no terminal frame waits. Under a
  steady terminal flood that queue fills and every bridge waits to send; a waiting bridge notices the hub's close only when the queue
  moves (or the link ends), so its threads and its place under the caps stay held until then. Priority cannot reorder bytes
  already queued for transmission.

## The hub's part (ADR-0088 Amendment A, `crates/agora-hub/src/preview_gate.rs`, `preview_net.rs`)
- **Origins.** A pool of the hub's ports (`agora hub run --preview-ports FIRST-LAST`, default the 16 after its own), one per carried
  forward, bound when its opener first enters and given back when the forward ends; the same certificate as the hub's. The node's
  probe refuses a forward to one of them (it answers with a hub certificate).
- **Entry.** `POST /api/preview/enter` with the session's bearer and `{"node", "forward"}` answers `{"port", "ticket"}` to the person
  whose device opened the forward (its `creator`; a forward opened on the node's control socket has none and is refused), only when
  the request's `Host` names the hub's own port (else `409 {code: preview.unavailable, reason: no_origin}`: a window behind a proxy or
  a tunnel cannot reach the other ports). The desktop app's window (ADR-0194) reaches the hub through its loopback tunnel, on a port
  that is not the hub's, and reaches the preview's port through a loopback mirror it opens: it adds `"mirrored": true` (only that literal
  counts), and then a `Host` that names a loopback address and a port (`127.0.0.1:<port>`, `localhost:<port>`, `[::1]:<port>`) is let
  in too; every other check stands, and a `Host` that is not loopback is refused as before. Refusals are `404 preview.unknown`, `403 auth.forbidden {reason: preview}`. The frame loads
  `https://<hub>:<port>/.agora-preview/enter?t=<ticket>`: a single-use, 60 s ticket for that port becomes the cookie
  `agora_preview_<port>` (`HttpOnly; Secure; SameSite=Strict; Path=/`) and a `302` to `/` with `Referrer-Policy: no-referrer`.
  Audit: `preview.enter` (the person, the machine, the forward, its port once the entry is let in, `0` for a refused one, and the
  outcome; audit rows carry `forward_id` and `port`, empty and `0` on every other row).
- **Each connection carries one request.** Its head (at most 16 KiB, strict HTTP/1.1, one `Content-Length` of digits at most and
  never beside a `Transfer-Encoding`) needs this port's token; every `agora_preview_*` cookie is removed, only this forward's
  `p<port>-<tag>_*` cookies go on with the prefix removed, `Host` becomes `localhost:<port>`, and the request asks for
  `Connection: close` (a WebSocket keeps `Connection: Upgrade`). Answer heads up to the final one are read: each `Set-Cookie` is
  renamed into the forward's partition, capped at the forward's end and made host-only, and the final answer says `Connection: close`;
  after it nothing more from the browser is relayed. A `101` the browser did not ask for ends the connection. Bodies are never read.
- **Only this preview's own requests.** Cookies ignore ports, so a page on another forward's port would send this port's cookie too:
  a request is refused (403) before its token is looked at unless `Sec-Fetch-Site` is `same-origin` or `none`, or `same-site` for a
  `GET` navigation into a frame or a document (the window's frame, the entry's redirect, a new tab); without `Sec-Fetch-Site`, a
  request whose `Origin` is not this port's is refused.
- **Deadlines.** The TLS handshake and the whole request head take 10 s at most together; the program's final answer head, 60 s.
- **Revocation.** A token is tied to the session it was asked from: it holds while that session exists and the device that opened the
  forward is still the person's and not revoked, so a sign-out, "sign out everywhere", a password change, the person's removal and a
  device's revocation end it, whichever process made the change. A forward that ends and a token past its 8 hours end it too; live
  connections, WebSockets included, are checked at every revocation in the hub and every 30 s.
- **Framing.** The window's page may frame the pool's ports on the host it was reached by (`frame-src 'self' https://<host>:<port>
  …`, only when previews are on and it came through the hub's own port; a page asked for by a loopback `Host` on a port that is not the
  hub's, as the desktop app's tunnel is, gets `'self' http://127.0.0.1:*` instead, the one form for the app's loopback mirrors, whose
  ports the hub cannot know), and every preview's final answer carries a second policy `frame-ancestors 'self' https://<host>:<hub port>`
  (a request that named a loopback `Host`, as a mirror's do, adds `http://127.0.0.1:*`: the app's tunnel port is not known to the hub),
  so no other site and no other forward's page frames it (a second policy only
  narrows the program's own). Browsers ignore `X-Frame-Options` once a `frame-ancestors` policy is present, so a program that sends only
  `X-Frame-Options: DENY` or `SAMEORIGIN` can be framed by the hub's window (and by itself): intended, since the pane must show it,
  and still limited to the window.
- **Who is told.** `PreviewChanged` goes to the person whose device opened the forward (to the owner for one opened on the node's
  control socket); `PreviewSuggested` to the owner, until a wider rule is decided (point 7 also names the person who started the
  agent; not yet).
- **On the node's link** the bytes ride a hub-originated `PreviewConnect` under the node's credit, and the hub writes preview frames
  only while no command waits for that node.

## The window's part (step 4)
The **Preview** panel (`apps/web/src/components/PreviewPane.tsx`): the forwards this browser's device opened (another device's are
listed with Close only), entered through `POST /api/preview/enter` into a frame on the forward's own origin, with its address, reload,
a new tab (a fresh entry), three widths and Close; opening a port signs `PreviewOpen` with this device (`preview-action-v1`);
`PreviewSuggested` is a card with an Open or View button and Dismiss. Without a note it says the agent started a server on the port
(the node's own notice, ADR-0088 Amendment B); with one it gives the agent's words. The window keeps one card per machine and port:
a suggestion without a note keeps the note the same agent gave for that port, and the node lets one repeat within the minute through
when it brings the note the first lacked. Dismiss hides that card in this window only, until a newer suggestion for the machine and
port. While a suggestion has arrived that the pane has not shown, More ⋯ carries a dot and its Preview row says so (by the
suggestion's own time, so no clock is compared with the window's). The agent's pane and full-size view show a **Preview** button in the header.
A narrow header shows the monitor with a dot and keeps the port in the button's name. The phone toolbar marks its Preview button the same way. The agent's ⋯ menu also offers **Preview** and
Dismiss, including on the phone (t-10944). These controls cover only that agent's suggestions the Preview pane has not shown in
this window, the newest with how many more, never the agent's note (that stays on the card), gone once the pane showed them, the port
is open as a preview, the person dismissed them or the agent closed. **Preview** brings the Preview pane (the phone's Preview screen)
and never opens the port. The forwards open before the window connected come from one `PreviewList` per
machine, asked when the pane is first shown in that window (each one is an Activity row); `PreviewChanged` keeps them current.
Opening a suggested or manually entered machine and port reuses an active forward this device already opened there. If a
machine explicitly selected in the manual chooser goes offline, the window asks for a fresh machine selection.

The terminal client (`agora tui`, `crates/agora-tui/src/suggested.rs`; t-11018) cannot show a page. A `PreviewSuggested` that comes
after its snapshot is one footer line, in the window's words, ending "Open it from Preview in the window". It never shows the agent's
note and opens nothing. A machine and port said within the minute are not said again (the node's repeat that brings a note), and no line
is put over a long notice open above the footer. Suggestions wait for a free footer and appear one at a time, oldest
first. At most 16 wait. A new arrival at that limit displaces the oldest waiting suggestion.

An address offer waits behind the current notice. When the footer is free, the newest offer is shown unless it expired.
An agent's open (ADR-0196, `crates/agora-tui/src/offered.rs`; t-11453) is a footer line too: "<agent> wants to open <host/path>.
Shift+O opens it here." Shift+O (`open-url.open`) asks the machine for the full address (`OpenUrlTake`) and opens it on the computer the
client runs on, only on the offer's own scheme, host and port; the address is never written down. In an SSH session (`SSH_CONNECTION`
or `SSH_TTY` set) or with no graphical session, that computer is not the person's: the line says to open it from the window, and
Shift+O takes nothing, so the full address never reaches that terminal. A loopback offer is its machine's own port: its line says to open
it from Preview in the window, and Shift+O does not open it.

## Remote preview measurement (2026-12-19, t-6735)

Blackview ran headless Chromium and a scratch 0.3.87 hub. A scratch 0.3.87 node on gmktec-ubuntu reached it through an SSH
reverse tunnel over Tailscale so both listeners stayed on loopback. A test shell started six Vite 8.3.8 servers on separate
ports. The window opened all six forwards before the baseline. Each active tab loaded a page importing a 512 KiB JavaScript
fixture. Load time runs from navigation to the test seeing the module's ready flag, eight parallel rounds per row with the
servers warm. The tabs then repeatedly fetched the transformed module without caching (1,223,609 bytes per response).

| Active tabs | Page load p50 / p95 (ms) | Total body MB/s | Key to echo frame p50 / p95 (ms) | Key to display p50 / p95 (ms) | PreviewList p95 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 0 | — | 0 | 3.1 / 7.4 | 36.4 / 36.7 | 7.6 |
| 1 | 53 / 121 | 32.93 | 2.6 / 4.8 | 34.7 / 36.6 | 7.5 |
| 3 | 86 / 138 | 69.69 | 4.2 / 7.8 | 36.4 / 36.6 | 12.4 |
| 6 | 140 / 226 | 93.67 | 7.8 / 11.3 | 36.5 / 36.7 | 13.2 |
| 6, staggered | — | 59.06 | 3.1 / 6.0 | 35.3 / 36.6 | 6.9 |

During each fetch loop the foreground terminal received 80 keys, with 30 ms between a displayed echo and the next key.
In parallel the window issued 80 `PreviewList` commands, waiting 50 ms after each answer. All 400 echoes and 400 answers
arrived. As in `scripts/perf-panes.mjs`, the echo frame is the first small terminal frame containing the typed letter.
Display includes the next animation frame after the terminal rows changed. Throughput counts completed response bodies
during the two probes (5–6 seconds). The last row kept the six pages open and staggered requests across tabs, starting
at most one fetch per tab every 125 ms.

At full load six tabs added 3.9 ms to the echo frame p95 and 5.6 ms to command p95 over idle. Display p95 was already
36.7 ms at idle. This run cannot establish compliance with ADR-0022's remote echo target. It includes SSH buffering and
browser scheduling, another project's tests ran on the node machine, and there was no independent network RTT sample.

**Recommendation.** Keep the rate and total at zero. Each ordinary HTTP response closes its connection, so a fresh request
can spend a fresh second's allowance. A per-connection cap above the module size would leave this burst intact. A lifetime
quota would eventually cut off healthy reloads. The staggered row suggests testing pacing across the node's whole preview
queue on a direct link before changing defaults. Only the test clients spaced requests here.

## Still open
- The owner's per-project port allow-list (the ADR allows it "later").
