# 0088. Preview an agent's local web server in the window
Status: Accepted
Date: 2026-11-19

Accepted: 2026-11-19 (the maintainer's explicit message in the merger chat: "ADR-0088'i kabul ediyorum"). The open questions' proposed answers stand.
Amended: Amendment A (Accepted 2026-11-27, the maintainer's answer; point 6 option (a)) answers how the hub carries a preview (step 3).
Amendment B (Accepted 2026-12-19, the maintainer's yes) has the node suggest a port that an agent's processes start listening on.

Builds on ADR-0020 (signed approvals), ADR-0067 (remote access and the screen password), ADR-0068 (a customizable workspace) and ADR-0070
(the hub owns whether a machine is online). Touches the threat model (networking) and the invariant "Secrets never leave the node".

Origin: the maintainer asked for a browser next to the terminal, the changes and the files in the window, so an agent's running app
(a dev server on `localhost:3000` on the node's machine) can be seen and used without leaving Agora.

## Context
- An agent builds a web app and starts its dev server on the node's machine. The server listens on `127.0.0.1` there. The window may be on
  another machine, a phone, or behind the hub on a VPS, so the address means nothing to the window.
- Reaching that port from the window needs a path that goes window -> hub -> node -> port. That path is a new network surface: whoever can
  open it can talk to any program listening on the node's loopback (databases, admin tools, the node's own control socket if it were TCP).
- The page it loads is code the agent wrote. It must not be able to read the window's session, the hub token or the approval keys, and it
  must not be able to reach other loopback ports by itself.

## Decision
1. **A preview is a named, owner-approved forward.** The node opens a forward only for a port the user (or an approved agent request)
   named, to the loopback of that machine (`127.0.0.1` or `::1`: dev servers on Windows often listen only on `::1`), never to another host. A forward has an id, a port, an expiry (default 8 hours) and a creator.
   Forwards are listed in the window and can be closed there; closing or node restart ends them.
2. **Opening a forward is a sensitive action** (ADR-0020): a user-signed approval verified on the node, naming the port. An agent may
   *suggest* a port ("my app is on 3000"), shown as a card with an Open button; it can never open one by itself. An allow-list of ports
   for a project is allowed later, set by the owner, never by the hub.
3. **Never the node's own ports.** The node refuses its own listening ports (control, hub link, holder, any port it knows it owns) and
   ports below 1024 unless the owner names them in policy. The hub cannot widen this list.
4. **Transport reuses the node-hub link.** The bytes ride a new multiplexed stream on the existing authenticated link (no new listener
   on the node). The hub relays opaque streams; it does not parse them. A stream has a size and rate budget, and input outranks output
   (ADR-0022); preview traffic never delays terminal bytes.
5. **The window shows the preview in an isolated frame.** The preview is served from its own origin (a separate host name or a
   per-forward subdomain on the hub, never the window's origin), loaded in a sandboxed frame without access to the window's storage,
   cookies or scripts. The forward URL is bound to the signed-in window (a short-lived, per-forward token, not the session cookie) so it
   is not a link that works for anyone who has it. No `allow-same-origin` together with `allow-scripts` on the window's origin.
6. **Remote-access rules still apply.** With a screen password (ADR-0067), a forward is reachable only after it. Without one, forwards
   are available only over the local or the owner's private network paths, and the window says so.
7. **WebSockets work (dev-server hot reload), nothing else is rewritten.** The hub does not edit the page; links that point at
   `localhost` inside the preview stay inside the sandbox and do not escape to the window's machine.
8. **Visible and stoppable.** The window shows an indicator when any forward is open, per machine, and a one-click "Close all
   previews". Opening and closing are written to the audit log (ADR-0020) with the port, never the content.

## Open questions for the maintainer
- Default expiry of 8 hours, or "until closed"? (Proposed: 8 hours.)
- A per-forward subdomain needs the hub to answer wildcard host names; with only an IP address or a path-only reverse proxy (a tunnel
  that gives one host name) that is not possible. Fall back to a separate port on the hub, or refuse previews in that setup?
  (Proposed: separate hub port where possible, otherwise refuse and say why.)
- Should a preview be allowed over a Cloudflare Tunnel? (Proposed: yes, behind the screen password.)

## Consequences
Schema (new messages for forward open/close/list and a stream channel; an ADR-gated schema PR with golden fixtures), the node (a
forwarder with the checks above), the hub (a relay, an origin per forward, audit rows), the web client (a Browser pane with address bar
limited to the forward, reload, open-in-new-window, device frame sizes, an indicator), the TUI (none at first), docs, threat model
(a new row: an agent's page against the window; a forward to a sensitive loopback port; a leaked forward link), tests with the fake
agent and a tiny local server, including an escape test (the preview page tries to read the window's storage, to reach another loopback
port and to open the node's control port: all must fail).

## Build order
1. Schema PR (messages and capability, fixtures) after acceptance.
2. Node forwarder and policy checks, with the escape tests.
3. Hub relay, origin per forward, audit.
4. Web Browser pane.

## Amendment A (Accepted, 2026-11-27): how the hub carries a preview (step 3)

The step-3 questions the decision left open (`docs/specs/preview.md`, "Not decided"), answered for the maintainer's decision. It
changes decision 4's "the hub does not parse them" for one thing only: the head of each HTTP request, as below.

1. **A preview origin is a port of the hub's, one per open forward.** The hub listens on a small pool of extra ports (default the 16
   ports after its own; `agora hub run --preview-ports 7450-7465`), the same TLS certificate, and gives each forward it carries one
   free port while the forward is open (released when it ends). Each forward is then its own origin: its page cannot read another
   forward's or the window's storage, and the window's session token lives in the window's `localStorage`, which a page on another
   port never sees (the hub sets no cookie of its own). A hub with no free port, or reached through one host name and port only (a
   tunnel or a path-only proxy), answers `preview.unavailable` with `no_origin` and opens nothing. Per-forward host names (a wildcard
   name) are a later option for hubs that have one.
2. **Only the opener connects** (the maintainer, 2026-11-27). The window asks the hub, with its session, for an entry ticket for a
   forward (`POST /api/preview/<forward>/enter`). The hub gives one only to the person whose device opened it (the forward's
   `creator`): 32 random bytes, single use, 60 seconds. The frame loads `https://<hub>:<port>/.agora-preview/enter?t=<ticket>`; the
   hub answers with a cookie named for that port, `agora_preview_<port>=<forward token>` (`HttpOnly`, `Secure`, `SameSite=Strict`,
   `Path=/`, no `Domain`; one name per port, because a browser keeps one cookie per name, host and path whatever the port, so one
   shared name would let a second preview log the first out), and a redirect to `/` with `Referrer-Policy: no-referrer` and
   `Cache-Control: no-store` (the ticket was in the URL; the hub never logs a query string). The forward token is random, bound to the forward and the person, and ends with the forward, the
   person's sign-out or removal, or after 8 hours.
3. **The hub reads every request head, and only the head.** Browsers send a host's cookies to every port of that host, so every
   request on a preview port carries the cookies of every forward on that host. For each request (HTTP/1.1, keep-alive included) the
   hub reads the request line and headers (at most 16 KiB, else 431), requires a valid `agora_preview_<port>` token for this port's
   forward (another port's name is not accepted), **removes every `agora_preview_*` cookie** before the bytes go on, and passes the
   rest unchanged. A WebSocket
   upgrade is checked the same way, and after its `101` the connection is relayed as opaque bytes. Bodies and responses are never
   read. Without a valid token: 401 and nothing reaches the node. HTTP/2 is not offered on preview ports (ALPN `http/1.1` only), so
   the head is always readable.
4. **The screen password applies** (ADR-0067): a remote window gets an entry ticket only after it, as for any command. Audit rows:
   `preview.enter` (forward, port, person), never content.
5. **What the window shows.** A Browser pane with the forward's address (path only), reload, open in a new tab (the same entry flow),
   phone and tablet sizes, and the forward's end time. The frame is `sandbox="allow-scripts allow-forms allow-same-origin
   allow-popups"` on the preview's own origin, which is safe there because that origin is not the window's; without
   `allow-popups-to-escape-sandbox`, so a popup the previewed app opens stays sandboxed (open in a new tab goes through the entry flow).
6. **The programs behind different forwards share one cookie jar**; the maintainer chose (a) on 2026-11-27. Cookies ignore the port, so app A's
   `session=` goes with every request to app B's port; B can also set cookies over A's names, or set so many that every preview's
   head goes over 16 KiB (431). Two forwards may front different programs (another project, an agent's server).
   - **(a) Chosen: partition the jar.** On a response head, `Set-Cookie: n=v` becomes `p<port>_n=v`; on a request head, only this
     port's `p<port>_*` cookies go on, with the prefix taken off. The hub then reads response heads too (a second, equally bounded
     exception to "does not parse"; bodies still never), and a page's `document.cookie` sees prefixed names (a script that reads its
     own cookies by name breaks; most dev servers set `HttpOnly` session cookies and are unaffected).
   - (b), not chosen: keep the jar shared, say so plainly in the window and the threat model (cookies are shared among the previews open on
     one hub), and leave per-forward host names as the real fix.
7. **Suggestions and changes** go to the opener only (`PreviewSuggested` to the project's owner and the person who started the agent
   that suggested it, `PreviewChanged` to the opener), until a wider rule is decided.

8. **Decided later the same day (the maintainer, one question with three answers)**, refining points 3 and 6:
   - **One request per relayed connection.** The hub adds `Connection: close` to each request head (a WebSocket upgrade keeps its
     `Upgrade`), reads that one request head and the response heads up to the first that is not `1xx` (or a `101`, after which the
     connection is opaque bytes), and relays everything else unread. It never tracks body lengths, so no head on a connection goes by
     unread: the program's final answer always goes back with `Connection: close` (so the browser never reuses the connection), the
     hub relays nothing more from the browser once that answer went back, and a request head with two `Content-Length`s or one
     beside a `Transfer-Encoding` is refused (review of the first slice). This replaces "keep-alive included" in point 3.
   - **The partition carries the forward too.** A renamed cookie is `p<port>-<tag>_<name>`, where `<tag>` is short and random per
     forward (the `-` keeps two forwards' prefixes apart), and its lifetime (`Max-Age`, `Expires`) is capped at the forward's end. A forward that gets a port another one used
     starts with an empty jar.
   - **`Host` is rewritten** to `localhost:<port>` (the forward's port on the node) before the head goes on, because development
     servers refuse a host name they do not know. `Origin` and `Referer` are left as the browser sent them.

Threat-model rows to add: cookies across previews (shared by the browser across ports; the hub strips its own and partitions the apps'
cookies by port, point 6), a leaked entry ticket (single use, 60 s, opener only, no referrer, not logged), and
the head parser (bounded, rejects malformed heads, never reads bodies).

## Amendment B (Accepted, 2026-12-19): the node suggests a port an agent starts listening on

Answers the open item "whether the node also raises `PreviewSuggested` by itself on noticing a listening port" (`docs/specs/preview.md`).
The maintainer said yes (2026-12-19, through the project leader). It widens decision 2's "an agent may *suggest* a port" to the
node. Nothing else changes: a suggestion is still only a card with an Open button, and opening still needs the person's signed
approval. No schema change: `PreviewSuggested` already carries an agent's id and a port, and its note is empty here.

1. **What is noticed.** A TCP port in the listening state that a process in a running agent's own process tree owns. Every process at
   or below the agent's recorded process counts: a terminal agent's program, an ACP agent's adapter, and a confined agent's program
   below its start step, which is where `npm run dev` lands. A plain terminal (the `shell` kind, where a person runs `npm run dev`
   by hand) is an agent here too, under the same rules, and its card goes to the person who opened it. It must listen on an address the forward can reach: `127.0.0.1`, `::1`
   or every address (`0.0.0.0`, `::`). A server bound only to another address is not suggested, because a forward could not reach
   it. UDP is not considered. Containers an agent starts (Docker) are not its descendants and are not seen. It must still listen,
   held by the same process through the same socket, at the node's next look, about 5 s later (t-12092, t-12344): a server that
   lives shorter than that, like a test's, is neither connected to nor suggested, even when its process opens the same port again
   before the next look, and a real server's card comes one look later than before. The socket is its inode on Linux, its creation
   time on Windows (about 16 ms a tick) and the kernel's socket on macOS (which may give a later socket a freed one's number; a
   Mac run on 20784dc50 gave a port opened again 50 ms later another one 3 times of 3, agent-24).
2. **The same port rules as an open, checked before the card.** The suggestion uses the checks `PreviewOpen` runs, in the same order:
   1024 or more unless the owner's `preview.privileged_ports` names it, never one in `preview.denied_ports`, never one of the
   node's own ports, never a port that shows a known hub's certificate, and it must answer on `127.0.0.1` or `::1`. A port refused
   for any of these is never suggested, and the node does not try it again while it keeps listening. A port this node already
   forwards is not suggested either. With no person acting, the node now connects to an agent's server by itself. It does so once
   per listener, and the connection carries a TCP connect and a TLS ClientHello (the known-hub check), never an HTTP request: a
   development server sees no request nobody made.
3. **Raised for the agent, as its own suggestion would be.** The event is `PreviewSuggested { agent_id: <the agent>, port, note: "" }`.
   It goes through the same limits as the mesh tool `preview_suggest`: the same port once a minute per agent, at most 10 different
   ports an hour. It goes to the same people (point 7 of Amendment A: the project's owner and the person who started the agent). The
   hub's scope drops a suggestion with no agent id, so the node never sends one. The window already keeps one card per machine and
   port, so an agent that also suggests the port with a note leaves one card.
4. **Once per listener, and it ends with the agent.** The node remembers each (agent, port) it suggested while that port keeps
   listening. A server that stops and starts again later is a new listener and is suggested again, within the limits of point 3. When
   the agent ends (it exits, is stopped, or the node stops), what was remembered for it is dropped. Nothing is written to disk.
   A listener whose process is in more than one agent's tree is never suggested, because it is not clear whose it is and a card goes
   to one agent's people. Those agents can still use `preview_suggest`.
5. **How the node finds the owner, per system** (`agora-platform`, `ListenerScan::round(pids) -> Vec<Listener { pid, port }>`, which
   keeps what it learnt between rounds and keeps only reachable addresses; no `cfg(target_os)` outside it):
   - **Linux:** ask the kernel's socket diagnostics (`NETLINK_SOCK_DIAG`, as `ss` does) once a round for the TCP sockets in the
     listening state, IPv4 and IPv6. The kernel filters by state, so the answer holds the machine's listeners only, with each one's
     address, port and inode. `/proc/net/tcp{,6}` lists every connection and is the fallback. Only when a socket inode appears that
     the last round did not have, read the `fd` links of the agents' processes (`/proc/<pid>/fd/*` → `socket:[<inode>]`) to find
     its owner. A round with no new listening socket reads no process's fds. Only the node's own network namespace is seen, which
     is also the only one a forward reaches.
   - **Windows:** `GetExtendedTcpTable` with `TCP_TABLE_OWNER_PID_LISTENER`, for IPv4 and IPv6. It gives the owning pid of every
     listener at once. Only a new (pid, port) pair is matched against the agents' trees. It is matched against trees read in the
     same round, and the process's start time is compared as the memory check does, so a reused pid never names another program's
     listener. The `IpHelper` feature is already a dependency. Built and measured on a Windows machine.
   - **macOS:** no system-wide table names owners without privileges, so the node asks each process in the agents' trees for its
     file descriptors (`proc_pidinfo(PROC_PIDLISTFDS)`), then a socket's state and local port
     (`proc_pidfdinfo(PROC_PIDFDSOCKETINFO)`, `TSI_S_LISTEN`). `libc` lacks the socket structures, so `agora-platform` declares
     them from `<sys/proc_info.h>`. Built and measured on a Mac.
   - Elsewhere: none (`Unsupported`). Nothing is noticed, and the mesh tool still works.
6. **The cost: a background round, never a hot path.** One round every 5 seconds runs on the node's own worker thread, and only while
   at least one agent runs. It is not on the terminal, detection or fan-out paths, and it takes no supervisor lock while it reads
   the system. Each round walks the agents' process trees (as the memory check does) only when the cheap system-wide step found
   something new (Linux and Windows), and on macOS walks them every round. The time of one round is measured per system, and the
   number goes in the build commit. If a round that found nothing new takes more than 5 ms on a machine, the interval grows
   (doubling, up to 60 s) until it does not. A round that found a new listening socket reads the agents' processes' descriptors,
   rarely and in proportion to those processes, so it does not count. Measured on Linux (gmktec, release, 2026-12-19, 588 TCP
   connections, 44 listeners):
   - The socket diagnostics read: p50 65 µs, against 4.8 ms for `/proc/net/tcp{,6}`.
   - A round with nothing new: p50 65 µs, max 172 µs.
   - A round with a new listener, looking through 239 processes (every process of the user, far more than eight agents' trees):
     p50 29 ms.

   The owner can turn the noticing off with the node policy key `preview.notice_ports = off` (default `on`), read when the node
   starts. The mesh tool is unaffected.
7. **Threat model.** An agent could already suggest any port, so the node's notice adds no authority. A program in an agent's tree
   can make the node suggest a port by listening on it, and the agent could do that anyway with the mesh tool. The checks of point 2
   keep a denied port, or the node's or a hub's port, off the card, as they keep it from being opened. The card names only a port
   and the agent: no process name, command line or page content leaves the node.

## Status of the build
1. Schema: done. `schema/agora/v1/preview.proto` (commands 102..105, results 26..28, events 80..81, frame kinds 20..22), capability
   `preview.v1`, error codes `preview.port_refused`, `preview.limit`, `preview.expired`, `preview.unknown`, `preview.unavailable`, golden
   fixtures, the signing domain `preview-action-v1` with vectors, and `docs/specs/preview.md`. The capability was not advertised until steps
   2 and 3 added it (the node's uplink lists `preview.v1` now); before that, node and hub refused the commands with `protocol.capability_missing`.
2. Node forwarder and policy checks: done. The forward table (`crates/agora-node/src/preview.rs`, tests in
   `crates/agora-node/tests/preview.rs`): open, close and list on the control socket and, signed under `preview-action-v1`, through the
   hub; the port rules (1024 and up unless the owner's `preview.privileged_ports` names one below, never one the owner's
   `preview.denied_ports` names, never the node's own ports, the port must answer on `127.0.0.1` or `::1`), at most 8, expiry
   (default 8 hours, at most 24), `PreviewChanged` on every open and end, every forward ended when the node stops. A port that shows a
   known hub's certificate, or a desktop app's recorded tunnel port, is refused too (review of 96786517). The relay is done on the
   control socket (`crates/agora-node/src/preview_relay.rs`): frames 20..22 under credit, chunk, rate and total budgets, at most 32
   connections per forward and 64 per node (one more ends at once with `BUDGET`, the maintainer's choice of 2026-11-27 instead of a new
   error code), the port checked again at every connect. The hub link carries connections too (`uplink_client.rs`: a local
   connection per preview connection, a 16-frame queue sent only while no answer or terminal frame waits, frames tied to their
   connection), and the node offers `preview.v1`. Measured (release, blackview, 2026-11-27): a command's round trip through the link
   p50 98 us / p95 147 us alone, p50 294 us / p95 459 us while one preview connection carries 749 MB/s, well inside ADR-0022's
   5 ms of Agora overhead for a remote node's keystroke round trip. Forward ids are 128 random bits (review of 6221f9c9). Done.
3. Hub relay, origin per forward, audit: built (2026-11-27), point 8 decided. `crates/agora-hub/src/preview_gate.rs` (the head
   gate, the cookie partition, tickets and tokens, the port pool, as plain data), `router.rs` (`connect_preview`: the hub's own
   `PreviewConnect` on the node's link, written only while no command waits), `preview_net.rs` (the per-forward listeners, the entry,
   the relay with the node's credit, revocation) and `POST /api/preview/enter` (`signin.rs`); `docs/specs/preview.md` "The hub's
   part", threat model T78. The audit row names the forward and its port (hub store schema 24). Left (follow-ups): point 7's scope with the window (step 4), the hub
   offering `preview.v1` to windows (done in step 4 below), and a benchmark under preview load before it is turned on in a release. Decided 2026-11-27 (the maintainer): only the person who opened a forward may
   connect to it through the hub; the per-forward origin follows the accepted open question (a separate hub port where possible,
   otherwise refuse and say why).
4. Web Browser pane: started (2026-11-27). The hub side of it: `preview.v1` in the hub's capabilities (a window's signed
   `PreviewOpen`, `PreviewClose` and `PreviewList` are routed; the hub's own connections reach a node that offers it), point 7's
   scope (`server.rs` `preview_visible`: `PreviewChanged` to the opener's person, `PreviewSuggested` to the owner), and the window
   page's `frame-src` for the preview origins. The pane: done (2026-11-27). The `preview` panel (`components/PreviewPane.tsx`,
   `net/preview.ts`): the forwards this browser opened, each entered with a fresh ticket in a frame on its own origin (sandbox
   `allow-scripts allow-forms allow-same-origin allow-popups`, no referrer), its address (the path this pane set), reload, a new tab
   (its own entry), full, tablet and phone widths, its end time and Close; a port opened on a machine with this device's
   `preview-action-v1` signature (vectors shared); the machines' suggestions as cards with Open; another device's forward listed with
   Close only; refusals in words (`no_origin` says to open the hub at its own address). The window asks each online machine for its
   open forwards once (`PreviewList`) and follows `PreviewChanged` after that. End to end in a real browser (2026-12-01):
   `scripts/e2e-preview.mjs` opens a port of a small HTTP server on the node from the panel and reads its page in the frame, loaded
   from the hub's preview port; it found the panel blank (a hook after an early return, React #310) and is in the Linux web CI job.
5. Suggestions: done (2026-11-27). The mesh tool `preview_suggest {port, note?}` (listed where the node takes it) raises
   `PreviewSuggested` for the asking agent, the note cut to 200 bytes and shown as text only, the same port once a minute per agent and
   at most 10 different an hour (`crates/agora-node/src/preview.rs` `Suggestions`); the window shows it as a card with Open.
6. The node's own notice (Amendment B): Linux done (2026-12-19). `agora-platform` `ListenerScan`
   (`crates/agora-platform/src/listeners.rs`, the socket diagnostics with `/proc/net/tcp{,6}` as the fallback) and the node's round
   (`crates/agora-node/src/preview_notice.rs`, the thread `agora-preview-notice`, `daemon/workers.rs` `notice_ports`). The open's
   checks are one function, `Previews::refusal`. The policy key is `preview.notice_ports`. Tests:
   `crates/agora-node/tests/preview_notice.rs` covers an agent's server and a confined agent's, a denied port, the key off, and
   another program's port. macOS done (2026-12-19, `8a3ece786`: the agents' processes' descriptors every round, `macos::listening`).
   Windows done (2026-12-19, t-10926, `5aca57b09`): `windows::tcp_listeners` reads `GetExtendedTcpTable(TCP_TABLE_OWNER_MODULE_LISTENER)` for IPv4
   and IPv6, and a new (pid, port) pair is taken only when its pid is in the agents' trees read in that round and the process under
   it started no later than the socket was made (the row's creation time against the process's, both FILETIMEs). Its two Windows
   tests passed in CI's Windows job (run 50450905122). Measured on WHITE (Windows 11 Pro 26300, `measure_a_windows_round`, the machine
   under its ordinary load of a node and six agents, three runs): 101 listening sockets, none without a creation time; a release round
   with nothing new p50 0.28 to 0.31 ms (max 0.53), with one new listener p50 0.30 to 0.33 ms (max 1.1). About five times Linux's 65 µs,
   still small for a round every 5 seconds.

