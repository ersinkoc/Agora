# 0196. A link or a browser-open from a machine's terminal opens where the person is
Status: Accepted 2026-12-19 (the maintainer, about 12:50, relayed by agent-224: "1 ve 2 için evet", the schema included), as recommended: A1, B1, sign-in steps 1 and 2, `links.open_in = window` by default, the macOS `open` shim, D1 to D3, D4 and D5 not now
Date: 2026-12-19
Task: t-11156

Proposed by gmktec-ubuntu/agent-58 for the project leader (agent-224), from the maintainer's request of 2026-12-19. When a link is
clicked in a terminal of a remote machine, or a program there opens a browser, the window must catch it, as similar tools do for
remote terminals. The maintainer added: "agents on my remote machines run under Agora; if they open a browser there I can't see it and
it gets messy". So this ADR also covers (D), a program that starts a real browser window on that machine. agent-14 (previews, the desktop app) and agent-249 read it before it goes to the maintainer. It needs a schema step
(one event, one command, one capability), so it needs the maintainer's explicit OK (AGENTS.md).

Builds on [ADR-0088](0088-preview-an-agents-local-web-server-in-the-window.md) (a preview is an owner-approved forward to a node's
loopback port; Amendment B, the node suggests a listening port),
[ADR-0194](0194-previews-inside-the-desktop-app.md) (previews inside the desktop app through loopback mirrors),
[ADR-0118](0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md) (a run's report token on its mesh socket),
[ADR-0067](0067-remote-access-screen-password-and-mobile.md) (remote access, the phone) and
[ADR-0050](0050-windows-agent-confinement.md) (confined agents). Touches the threat model (networking, untrusted terminal content).

## Context

- **A click.** `apps/web/src/terminal/renderer.ts` `activateLink` hands an OSC 8 link or a plain address to `links.ts` `openLink`,
  which opens any `http`/`https` address without credentials in the person's own browser (`noopener,noreferrer`). The desktop app
  does the same through the system's opener (`docs/ux/main-window.md`, "Links in the desktop app"). So `http://localhost:5173/` printed
  by a dev server on a remote node opens the **person's own** `localhost:5173`: the wrong machine. At best nothing answers there, and at
  worst a different program on the person's computer does.
- **A program opens a browser.** Programs that want a browser (an agent's sign-in, `gh auth login --web`, a test runner's report, a
  dev server's "open in browser") run `$BROWSER`, `xdg-open`, `open` or `start` on the node's machine. On a headless node this fails
  (most programs then print the address and wait). On a node with a desktop, it opens a browser in front of whoever sits at that
  machine, usually nobody. Agora sees none of it.
- **Sign-in callbacks.** Many sign-in flows (OAuth with a loopback redirect) open the provider's page and wait on
  `http://localhost:<P>/callback` **on the node**. The provider sends the person's browser to that address after the sign-in. From the
  person's computer, that address is their own machine, so the callback never reaches the waiting program. Programs that offer a
  device code or a pasted code (Claude Code's pasted code, `gh`'s one-time code) need only the first page to open.
- What exists: a forward to a node's loopback port is opened only by the person's signed action (ADR-0088 decision 2). It refuses the
  node's own ports and ports below 1024 (decision 3) and shows in the Preview pane, inside the desktop app through a mirror (ADR-0194).
  An agent can only *suggest* a port (`PreviewSuggested`, `preview_suggest`), never open one.

## Options

### (A) A loopback link clicked in a machine's terminal

- **A1. Through Preview (recommended).** A link whose host is loopback goes to the Preview pane instead of the person's browser. Loopback
  means `localhost`, a name ending in `.localhost`, `127.0.0.0/8`, `::1` or `0.0.0.0`. The pane names the machine and the port with
  **Open**: one click, no second question. It reuses a forward this device already has to that machine and port. It never opens
  without the click: the link's text is the program's (untrusted), and a forward still names its port in the person's signature.
  Once open, the frame goes to the link's own path and query (below). Other links keep today's `openLink`.
- **A2. Ask each time** ("Open on <machine> or on this computer?"). One more question on every click. It answers the rare case where the
  window and the node are on the same computer, which A1 also handles: a forward to its own loopback works there too.
- **A3. Leave it** (today): wrong for every remote machine.

The path: today a forward's entry (`/.agora-preview/enter?t=…`) ends in a `302` to `/`. A1 adds one optional entry parameter, `to`, an
absolute path with its query, at most 2 KiB, and the hub's `302` goes there instead. It must never become an open redirect or split
the answer's head (agent-249's and agent-14's reads). The hub refuses a bad `to` and never strips it:
- It is refused when it has any byte below 0x20, 0x7f or a `\` anywhere. A CR or LF would split the `Location` header; browsers drop
  a tab or a newline inside an address and read `\` as `/`, so `/\t/evil.example` or `/\evil.example` would become `//evil.example`.
- It must start with exactly one `/` followed by something other than `/`. It is then resolved against a fixed base
  (`https://preview.invalid/`); the result must keep that origin, and its serialized path must still start with a single `/`. Only
  that path and its query go into `Location`, percent-encoded as given.
- The hub's tests name at least `//x`, `/\x`, `/%5Cx`, `/\t/x`, a decoded `/%09/x`, `/\r\nSet-Cookie:x`, a CR LF pair and 2 KiB + 1.
- `to` is used once, with the single-use ticket it came with. The hub never logs or stores it: in step 2 below it holds a sign-in's
  code. The hub's access log and tracing never record an entry's query, which already holds the ticket `t=`; the build checks that
  they do not today.
- **Inside the desktop app no `to` is needed.** ADR-0194's mirror holds the entry itself, and the window frames the mirror's address
  with the link's path. The window cleans that path by the same rules (a same-origin path only), so the app opens a link's own page
  even with an older hub. Only the browser's path needs the hub's `to`.
- **A forward is reused** only when it is for the same machine and port, opened by this device, and not expired. A mirror in the app
  whose 8-hour life ended is opened again (`preview_mirror_open` replaces it).

This is an addition to the hub's HTTP API. It is not in `schema/`. An older hub ignores the parameter and lands on `/`. The rest of A1
is window-only: the window already knows each pane's machine, and Preview's open and enter need nothing new.

### (B) A program on a node asks to open an address

- **B1. Offer it in the window (recommended).** The node gives every terminal and agent it starts a way to hand an address to Agora
  (below). The node passes it to the windows of the person who started that agent, and the window **offers** it on that agent's pane:
  "<agent> wants to open accounts.example.com/oauth/authorize · Open · Dismiss". Nothing opens by itself.
- **B2. Open it automatically in the person's browser.** One less click, but a program, or anything an agent ran, could put any page
  in front of the person. Rejected: terminal and mesh content is untrusted.
- **B3. Print only.** The node does nothing and the program prints its address, which the person clicks (then A applies). This is today
  for programs that print. It misses programs that only open, and every callback still goes to the wrong machine.

**How a program hands an address over (B1).**

- **`agora open-url <address>`**, a subcommand of the node's own binary. It reaches the node on the agent's mesh socket
  (`AGORA_AGENT_SOCKET`) with the run's token (`AGORA_REPORT_TOKEN`, ADR-0118), so the node knows which agent and run asked.
  - A terminal that has no token today (a plain Shell) gets one scoped to `open-url` only. The node refuses it for a state report, a
    stand or any other token-gated call on the mesh socket, so a shell's child gets no reporting identity it never had.
  - Where the platform gives the peer's process id (Linux `SO_PEERCRED`, macOS `LOCAL_PEERPID`), the node also checks that the caller is
    in that agent's process tree. That platform code lives in `agora-platform`.
  - It answers at once ("offered in the window") and exits 0, so the program goes on waiting for its callback as it would for a
    browser.
- **`BROWSER`**: the node sets `BROWSER` to a small launcher it writes under its own folder, `<home>/bin/agora-browser`, which runs
  `agora open-url "$1"` (`.cmd` on Windows). This catches Python's `webbrowser`, Rust's `webbrowser`, `gh` and the other CLIs that honour
  `BROWSER`.
- **Per system, on `PATH`, where safe:**
  - **Linux**: an `xdg-open` shim first on the agent's `PATH`. It takes a single `http`/`https` argument; anything else (a file, a
    `mailto:`) goes to the real `xdg-open`, found on the rest of `PATH` with the shim's own folder skipped, so it never calls itself.
    Also `sensible-browser`, `x-www-browser` and `www-browser` (Go's `pkg/browser`, for one, tries these and not `BROWSER`).
  - **macOS**: an `open` shim on the same rule (one `http`/`https` argument; else `/usr/bin/open` with the same arguments). `open` is used
    for much more than browsers, so the shim never touches other arguments.
  - **Windows**: `BROWSER` only. `start` and `rundll32 url.dll` call the shell directly and cannot be caught without hooking the
    process, which Agora does not do.
  - A program that bundles its own opener (some npm packages ship their own `xdg-open` copy) or calls one by absolute path is not
    caught. It behaves as today: a browser on that machine, or its printed address.
- **When the node keeps the local opener.** A node setting `links.open_in` takes `window` (default), `here` or `auto`.
  - `window` routes every program's open to the person, also on a machine with a screen. This is what the maintainer asked for: a
    browser opened on a remote machine's screen is one nobody sees.
  - `here` keeps today's local opener; the node sets no `BROWSER` and installs no shims. It is meant for the person's own computer when
    it also runs a node: there, an offer in the window costs one click that today's `open https://…` does not.
  - `auto` means `window` when the machine has no graphical session the node can see (Linux with neither `DISPLAY` nor
    `WAYLAND_DISPLAY` in the node's environment, a Windows service session, a macOS node started with no user's GUI session), and
    `here` otherwise.
  - The window's Settings, on the machine's page, offer the choice. It is a node policy, so the hub cannot change it (ADR-0020).

**What the window gets.**

- **No address in the event store.** The node keeps each offer in memory for 10 minutes and sends an event,
  `OpenUrlOffered { agent_id, offer_id, scheme, host, port, path (cut to 120 characters, no query, no fragment), loopback: bool,
  callback_port (0 when none), expires_at_ms }`. The full address can carry a sign-in's state or a one-time code, so it is never in the
  event, the event store or an audit row, and never in a log line. It reaches only the person who presses Open.
- **Open** sends `OpenUrlTake { offer_id }` to the node, answered by `OpenUrlTaken { url }`. Only the person who started the agent may
  take it, the rule the hub already uses for `PreviewSuggested` (ADR-0088 Amendment A point 7). The take may repeat while the offer
  lives, so a sign-in can be retried.
- **Capability** `open_url.v1`: a node that offers it sets `BROWSER` and the shims. A window or hub without it changes nothing.
- **The address the node accepts:** `http`/`https` only, no user name or password, at most 2 KiB, and a host the URL parser
  accepts. The window shows it as the browser reads it (punycode host, `\` as `/`), never in the program's own spelling, as the terminal
  link hover does (t-5244).
- **Floods.** At most 3 offers a minute per agent and 5 waiting per agent (the oldest goes). An address equal to a waiting one renews
  it instead of adding one. The window shows the newest offer with "and N more".

**A sign-in that waits on the node's localhost.** The node marks an offer `callback_port = P` when its query has a `redirect_uri`,
`redirect_url` or `callback` parameter whose host is loopback with port P. The parameter is percent-decoded once and parsed as an
address before its host and port are read. One that does not parse, or has no explicit port, means no callback, never a guess. Then:

1. **Codes first.** The pane's line says to prefer the program's device-code or pasted-code way when it has one; for those, Open is the
   whole flow. This is the safest way, and it is no work for Agora.
2. **Finish by address (every window, recommended).** After **Open**, the line becomes "Finish sign-in: paste the address your browser
   stopped at" with a field. The browser shows "can't connect to localhost:P" and the person copies that address. The window checks
   that its host is loopback and its port is P, then opens it through a forward to P on the agent's machine (A1, with `to` = its path
   and query). The waiting program gets its callback on its own machine. The forward is the person's own signed open, as any preview.
3. **The desktop app catches it (a later, separate decision).** During the offer's life, the app may listen on the person's own
   `127.0.0.1:P` and carry that one callback to the forward on P. Then the redirect completes with no paste. It is not an ADR-0194
   mirror, and that code is not reused unchanged (agent-14's read):
   - P is a port the provider chose (often 3000, 8080 or 1455). It may be taken by the person's own dev server, and binding a
     well-known port opens a window for any program on that computer.
   - The callback arrives as a cross-site top-level `GET` from the provider (`Sec-Fetch-Site: cross-site`), which a mirror refuses by
     design.
   - Its own rules would be: `GET` only, only the callback's path, one request and then close, `Host` exactly `localhost:P` or
     `127.0.0.1:P`, never a credential cookie set in the webview, a few minutes at most, and its own threat-model row.
   - Until it is decided, step 2 is the way.

### (C) Where the person sees it

- **The agent's pane.** Its offers show in one line under the pane's head, the same place and style as t-10944's "Started a server on
  port N" line: "<agent> wants to open <host/path> · Open · Dismiss", or "· Preview" for a loopback one. This is in the pane, the
  full-size view and the phone's agent screen. Dismiss is window-local, as for suggestions.
- **The Preview pane.** A loopback offer, and a clicked loopback link (A1), open there.
- **The phone.** The same line on the agent screen. Open opens the phone's browser; loopback ones go to the phone's Preview screen.
- **The terminal client (`agora tui`).** The footer says "<agent> wants to open <host/path>" (as t-11018 does for suggestions), and a key
  opens it on the computer the TUI runs on, through `agora_platform::open_url`, which is the person's. A loopback one says to open it
  from Preview in the window, since the TUI has no frame.
- **More ⋯** carries the same dot as for an unseen suggestion (t-10930) when an offer waits on an agent not on screen.
- **A browser in an agent's tree (D2).** It is the same line on the pane, with Close, and View when it has a DevTools port. The
  machine's page lists the browsers open on it, so one on an agent not on screen can be found and closed.

### (D) A real browser window that a program starts on the machine

Some programs open a browser window themselves, not through an opener: a headed Playwright or Puppeteer run, a Chrome DevTools MCP
server, `npx playwright show-report`, an agent's "browser use" tool. They start Chromium, Firefox or WebKit directly. On a machine with
a desktop session that window shows on its screen, where the person is not. On a headless machine the program either runs it headless
or fails.

- **D1. Opens are not shown there (with B).** With `links.open_in = window` (the default above), every open that goes through
  `BROWSER`, `xdg-open`, `open` or the `sensible-browser` family is offered to the person, and no browser opens on the remote screen.
  This needs nothing beyond B.
- **D2. The node says when a browser runs in an agent's tree (recommended).** The node already walks each agent's process tree for its
  listeners (ADR-0088 Amendment B, `agora-platform` `listeners.rs`). The same walk can notice a browser by its executable: `chrome`,
  `chromium`, `google-chrome`, `msedge`, `firefox`, Playwright's `headless_shell`, WebKit's `MiniBrowser` and the `.app` and `.exe`
  equivalents. It reads the command line only to tell three things: whether it runs `--headless`, whether it has
  `--remote-debugging-port=<N>`, and which process is the browser's root, not a renderer child. It keeps nothing else and logs no content.
  It never reads a process's environment, which in an agent's tree holds its tokens (the refusal recorded for t-10984):
  - On Linux it reads `/proc/<pid>/cmdline`.
  - On macOS `KERN_PROCARGS2` returns the arguments and then the environment, so the reader takes exactly `argc` strings and stops.
  - On Windows it asks for the command line only (`ProcessCommandLineInformation`), never the process environment block.
  - A new event, `BrowserSeen { agent_id, browser_id, kind (chromium/firefox/webkit), headed: bool, devtools_port (0 when none) }`, is
    sent when it appears, and `BrowserGone { agent_id, browser_id }` when it ends. Each agent shows at most 4.
  - The pane's line says "A browser is open on <machine> (<agent>)", or "A headless browser is running" for a headless one, with
    **Close**.
  - **Close** asks the node to end that browser's process tree. It is the person's action on their own agent's process, checked on the
    node: the browser is still in that agent's tree, with the same start time. It does not stop the agent. For an agent that drives the
    browser, ending it is the same as the browser crashing, so that agent sees an error.
  - Cost: an executable-name match in the existing walk, two events, one command. The walk only looks at browsers when the agent has
    a new process, as for listeners.
- **D3. See it through Preview, when it has a DevTools port.** A Chromium started with `--remote-debugging-port=N` listens on the
  node's loopback port N: Puppeteer does this by default (on a random port), and so does anything started with that flag by hand.
  **View** opens that port through Preview (A1). There Chromium's own page lists the open tabs, and its DevTools shows each one live,
  with a screencast, through the forward's WebSocket.
  - The node's own port suggestion (ADR-0088 Amendment B) names such a port as a browser's, not as the agent's app.
  - This reuses the forward and needs no new code on the node. A Playwright browser started with `--remote-debugging-pipe` (its
    default) has no port, so it gets only D2's line and Close.
  - It must be measured before it is promised. Recent Chromium versions check a DevTools WebSocket's `Origin` and refuse one they were
    not started to accept (`--remote-allow-origins`). The forward sets `Host` to `localhost:N` but carries the preview origin as
    `Origin`, so whether View works depends on how the program started its browser.
  - The risk is the person's own: DevTools controls that browser fully, its cookies and logged-in pages included. Opening it is the
    person's signed forward to that port, as any preview, and the pane says once that View controls that browser.
  - The element-selection bridge (ADR-0152) is never put into a DevTools origin.
  - The `Origin` measurement covers both paths: the browser's preview origin, and in the app a mirror's `http://127.0.0.1:<M>`.
  - **Measured (macOS, Chrome 159, headless, a scratch profile, 2026-12-20; raw handshakes to `--remote-debugging-port`):**
    - Without `--remote-allow-origins`, a WebSocket that carries any `Origin` is refused with 403, the page's and the browser's endpoint
      alike, whatever the `Host`: the preview origin `https://<hub>:<port>`, the mirror's `http://127.0.0.1:<M>` and
      `http://localhost:<N>` all fail. Only a handshake with no `Origin` is accepted. A browser page always sends one.
    - With `--remote-allow-origins=<origin>` only that exact origin is accepted; with `=*` every one is.
    - `Host` must be an IP address or `localhost` (else 500): the forward's `localhost:N` is right. The HTTP side (`/json/list`,
      `/json/version`) ignores `Origin`, and Chrome serves its own `/devtools/inspector.html`, so the tab list and the frontend load
      through a forward; it is the frontend's WebSocket that is refused.
    - So **View works only for a browser started with `--remote-allow-origins=*`** (or the exact origin, which the program cannot
      know). A plain `--remote-debugging-port=N` start, and any default of a program that connects from Node without an `Origin`
      (Puppeteer) does not work, and Playwright's default (`--remote-debugging-pipe`) has no port.
    - Not measured: Firefox and WebKit (no DevTools port of this kind), and Edge (it follows Chromium).
  - **Consequence for the build.** The node already reads a browser's arguments, so it can say whether `--remote-allow-origins` names
    `*`: View is offered only then, and otherwise the line says nothing about DevTools (never a button that cannot work). That is one
    more field on `BrowserSeen` (a schema change, so the maintainer's word first). Stripping `Origin` in the forward would make every
    such browser work but removes the browser's own protection against a page driving it from another origin: not proposed.
- **D4. Agora takes its own screenshots or a screencast (not now).** The node would speak the DevTools protocol to the agent's browser,
  or run each agent's browsers in a virtual display (Xvfb on Linux) and stream that display through a forward (VNC). It works for
  every browser and any window, but costs a protocol client or a display server and a viewer in the node and the window, plus a
  sizable new surface. It is not proposed now, and it can come later on top of D2 if D3 falls short.
- **D5. Hide the screen from agents (a Linux option).** `agents.display = none` would start agents without `DISPLAY` and
  `WAYLAND_DISPLAY`, so a headed browser cannot open a window: it fails at once, and most tools then go headless. It is simple, but it
  breaks an agent's legitimate GUI test, and macOS and Windows have no equivalent. It could be a machine setting, off by default. It is
  an open question, not part of the recommendation.

## Recommendation

A1 and B1 together, with sign-in steps 1 and 2 now and step 3 (the desktop app's callback catcher) as a later decision. For (D): D1
(B's default `links.open_in = window`), D2 (the node says a browser is open and can close it) and D3 (View through Preview where a
DevTools port exists, after it is measured). D4 and D5 are not proposed now. Build order once accepted:

1. **A1, window only.** Loopback links go through Preview, plus the hub's `to` parameter. Check: vitest, e2e on a throwaway node,
   Docker visual.
2. **Schema step.** `OpenUrlOffered`, `OpenUrlTake` and `OpenUrlTaken`, and `open_url.v1`, with fixtures. agent-249 reads.
3. **The node.** `agora open-url`, the token and peer check, `BROWSER`, the shims, `links.open_in`, the offer table and its limits.
   Tests with `agora-fake-agent` and a fake program that runs `$BROWSER` and `xdg-open`.
4. **The window.** The pane line, Open/Take, finish by address, and the phone.
5. **The TUI footer line.**
6. **D2 and D3.** The browser walk in `agora-platform`, `BrowserSeen`/`BrowserGone`, Close, the pane line and View; the
   `--remote-allow-origins` measurement first.
7. **Docs.** The threat model rows, `docs/ux`, and the manual.

## Risks and how they are met

- **Phishing through a program-chosen address.**
  - Nothing opens without the person's click.
  - The line shows the real host, as the browser reads it, first, and never the program's text.
  - Only `http`/`https`; no credentials.
  - An offer carries no Agora authority: opening it is the same as clicking a link.
- **A loopback link aimed at a sensitive port.** A1 opens nothing until Open. The forward keeps ADR-0088's refusals (the node's own
  ports, below 1024), and it names the port in the person's signature.
- **Secrets in addresses.** The full address stays on the node (in memory, 10 minutes). It reaches only the person who takes it and is
  never in an event, the event store, an audit row or a log line. Two things pass through the hub with a secret in them, and the hub
  never logs or stores either: an `OpenUrlTaken` answer it relays (the full address), and a preview entry's `to` (in step 2, the
  callback's code), whose query the access log and tracing never record. The threat model's row names both.
- **A flood of offers.** 3 a minute and 5 waiting per agent; repeats are merged; the window shows the newest offer.
- **Confined agents (ADR-0050, ADR-0160).** The launcher and shims run inside the same confinement. They reach only the agent's own
  mesh socket, which the confinement already allows; their folder is read-only to the agent. A confined agent gains no new way out.
- **The holder.** Terminals run under the holder. The variables are set when the terminal starts, so a terminal the holder keeps
  across a node restart keeps them, and its offers end with the node (the table is in memory). After the restart the program's next
  open is offered again.
- **Closing a browser (D2).** Close ends only a browser root process in that agent's own tree, checked again on the node by its start
  time, so a process id reused by another program is never ended. It never stops the agent, and the hub cannot send it on its own.
- **Reading command lines (D2).** Only for processes already in an agent's tree, and only the three facts named. Nothing is kept or
  logged, and no process environment is read on any system (see D2).
- **The `open-url` token of a plain Shell.** It is good for `open-url` only, never for a report or a stand.
- **The shims.** They pass anything but one `http`/`https` argument to the real opener (by absolute path on macOS; on Linux by `PATH`
  with their own folder skipped), so other uses of `xdg-open` and `open` work as before and never loop.
- **An agent that types its own address into another agent.** Unchanged: mesh content never opens anything (invariant). An offer is
  only ever from the agent's own process tree.

## Consequences

- **Schema:** for (B) one event, one command and its answer, and one capability. For (D) two events and one command. Additive;
  fixtures added.
- **Hub:**
  - routes `OpenUrlTake` like the preview commands;
  - gives an offer only to the person who started its agent;
  - adds `to` on a preview's entry.
- **Node:**
  - `agora open-url`, the launcher and shims, `links.open_in`;
  - the offer table;
  - a peer-pid check in `agora-platform` for Linux and macOS;
  - the browser walk and Close (D2), in `agora-platform` per system.
- **Window:**
  - loopback links through Preview;
  - the offer line, finish by address, the phone.
- **The TUI:** a footer line.
- **The threat model:**
  - a row for program-chosen addresses (phishing, floods, secrets in addresses);
  - a row for the callback path;
  - for step 3 later, the person's local listener.
- **Docs:**
  - `docs/ux/terminal-fidelity.md` (links);
  - `docs/ux/main-window.md` (links in the desktop app);
  - `docs/specs/preview.md` (`to`);
  - a new spec section for offers.

## Decision

The maintainer accepted the recommendation on 2026-12-19 (about 12:50, relayed by agent-224: "1 ve 2 için evet"), the schema
included. The open questions below are answered as proposed:
1. A loopback link goes through Preview on every machine.
2. A program's open is offered in the window, never opened by itself.
3. `links.open_in` is `window` by default.
4. The macOS `open` shim is installed.
5. Sign-in steps 1 and 2 are built now; the desktop app's catcher is its own later decision.
6. D2 and D3 are built (D3 after its measurement), and D4 is not.
7. D5 is not built now.
8. The schema is as written, with field numbers given at the schema step.

### Build notes

The order is the recommendation's: the schema step first (its numbers from `origin/main`'s last fields, sent to agent-224), then the
node (`agora open-url`, the launcher and shims, the offers), the hub, the window, then D2 and D3. agent-249 reads every step, and
agent-14 reads the preview and desktop parts. These constraints from agent-249's and agent-14's reads are checked in each read:
1. **`to`.** No byte below 0x20, no 0x7f, no `\`; exactly one leading `/`; resolved against a fixed base and same-origin; refused,
   never stripped; the red cases named under (A) are hub tests.
2. **The hub keeps no secret.** It never logs or stores an entry's `to` or an `OpenUrlTaken` answer, and its access log and tracing
   never record an entry's query. The threat model's row names both.
3. **A plain Shell's token** is good for `open-url` only, never a report, a stand or another token-gated call.
4. **The shims** find the real opener with their own folder skipped (absolute `/usr/bin/open` on macOS), so they never loop.
5. **D2 reads arguments only.** `argc` strings of `KERN_PROCARGS2` on macOS, `ProcessCommandLineInformation` on Windows, never a
   process environment.
6. **`redirect_uri`** is percent-decoded and parsed before its host and port are read; one that does not parse is no callback.

Two more from agent-224 for the build:
- **Field numbers** (reserved from `origin/main`, one schema step for (B) and (D) together): `Event` 143 `open_url_offered`, 144
  `browser_seen`, 145 `browser_gone`; `CommandRequest` 234 `open_url_take`, 235 `browser_close`; `CommandOk` 112 `open_url_taken`. The
  capabilities are `open_url.v1` and `browser.seen.v1` (a node that reports browsers and takes `BrowserClose`).
- **`links.open_in` in this build** lives in the node's configuration, set on that machine with `agora node config`. The window shows it
  read-only. It is not changed from the window here, because a node policy needs a device-signed command (ADR-0020), and that signed
  window setting is a later small amendment.

From the node step (step 3a, t-11341):
- **No `agora node config` exists**, so `links.open_in` is a line of the machine's policy file (`<data>/policy`), the file the owner
  writes and the hub cannot change. It takes `window` (the default) or `here`. Any other value, and an unreadable file, is `here` and
  a line not understood: an offer sends an address's host and path to the window, so a typo never starts that. `auto` comes with the
  shims (step 3b), with the platform's own test for a graphical session.
- **Refusals** are one error code, `open_url.refused {reason}`: `address`, `rate`, `token`, `process`, `disabled`, `expired` (agent-224's
  OK: an error code serves this accepted ADR and is not a schema change).
- **Order of the checks** on an open: the process (T80), the run's token, the policy, the address, then the agent's rate. A process
  outside the agent never makes the node read its policy or spend the agent's rate.
- **A take's answer** is never kept for an idempotency key, so the full address stays in the offer table alone and for its life
  alone. An offer's path goes through the event's secret redaction too.
- **Who can take** (agent-249's read). The hub gives a take only to the agent's owner or the person who started it. The node also
  answers `OpenUrlTake` on its local control socket, so a process of the same user outside confinement can take any agent's offered
  address there, as it can already read the agents' terminals. Step 3b and the threat model's row promise no more than that.
- **Offer ids are sequential** (`o-N`). A take must name the right agent too, and the hub checks who started it. If an id is ever
  shown in an address or a log line, it becomes random.

From the hub and window step (t-11425):
- **The hub** only agrees on `open_url.v1`: the relay, the owner-only take and the blank arm on a link that did not agree came with the
  schema step. It keeps no offer, and a take's audit row names its action alone. The take stays the unscoped owner's: a member who
  started an agent is sent its offers but has no Open until a later step checks who started it, so the window shows the line only where
  previews are offered (a person who owns machines).
- **Open checks the answer** before it opens anything: `http(s)` with no user or password, on the offer's own scheme, host and port. A
  machine cannot send the window elsewhere than the offer it showed. It opens with `noopener,noreferrer`, as a terminal link does.
- **A loopback offer** is also a card in the Preview pane (one per machine and port, as a suggestion) and its line says Preview. The
  path is not carried yet: that needs (A)'s `to`.
- **Not in this step:** the More ⋯ dot for a non-loopback offer on an agent not on screen (a loopback one has it as a card), and the
  TUI footer.

From the launcher step (step 3b, t-11342):
- Each run with the launcher gets its own socket and token variables, `AGORA_OPEN_URL_SOCKET` and `AGORA_OPEN_URL_TOKEN`
  (t-11536). A host can remove its reporting credentials before starting a program and leave this pair for link offers.
  Only `agora/open_url` accepts this token. The process tree check still applies. A hookless run gets no reporting
  credentials for opening links (ADR-0190 decision 5).
- For older nodes, the opener uses the reporting pair only if both link variables are absent. An incomplete pair fails
  without printing the address or trying a local browser.
- Windows uses a native `agora-browser.exe` copy of the binary. This corrects the `.cmd` detail in option B so an address stays
  one argument and never passes through a batch interpreter. The copy enters `open-url` before CLI options or commands are read.
  Each node start checks that the copy still holds the program's bytes. Since 2026-12-26 a note beside it (`agora-browser.exe.same`:
  volume, file id, size, written and change time of both files) spares the reading while neither file changed. A missing, unreadable
  or different note means the whole comparison. The start gives the copy its access again, which moves its change time,
  so the copy is looked at before that and noted anew after it.
- The node reads `links.open_in` at startup to install the helpers. Restart the node and launch a fresh terminal to change the
  environment. Each offer also checks the current policy. An unreadable policy or an unknown value keeps opens local.
- With `auto`, Linux checks for a nonempty `DISPLAY` or `WAYLAND_DISPLAY`, macOS checks the Aqua bootstrap session and Windows checks
  whether the process's window station is visible.
- Only `bin/openers` goes first on the agent's path. Files and commands with options keep their local opener. A plain Shell has a
  separate per-run token that only the open check accepts. A process taken up from a holder needs a fresh launch for a new token.

From the More and terminal client step (t-11453):
- **More ⋯** lights its dot for an offer of an agent not on screen that More has not listed yet: "new", not "waiting", so opening More
  puts it out while the rows stay. Its rows name the agent and the host and bring the agent; they open nothing. The phone's More waits
  for its new bar (follow-ups.md).
- **The terminal client** says the newest offer in its footer. Shift+O takes it and opens it on the client's computer, with the window's
  check of the answer; a loopback offer's line sends the person to Preview and Shift+O leaves it alone. A client run over SSH, or with no
  graphical session, is not where the person is (D1): its line sends the person to the window, and Shift+O takes nothing.

From the D2 node step (t-11594, the window's pane is the next step):
- **The scan** is the node's own thread, every 5 s while agents run (as the port suggestions are, with the same back-off). It walks each
  agent's tree from one reading of the process table, matches a process's short name against the browsers' names (the whole name, so
  `Google Chrome Helper (Renderer)` is not one), and reads the arguments of a matching process once for its life. A Chromium process with
  `--type=` and a Firefox one with `-contentproc` are helpers, never roots, and a browser whose parent is itself a browser process (a
  distribution's `google-chrome` script and the program it starts) is not a second root: the script is. A process that two agents'
  trees both reach is no agent's, as for ports.
- **Arguments only.** Linux reads `/proc/<pid>/cmdline`. macOS reads `KERN_PROCARGS2`, takes `argc` strings, and wipes the buffer (the
  kernel puts the environment in it behind the arguments). A test starts a process with a secret in its environment and checks that
  neither reader returns it. Each argument is cut at 4 KiB and at most 256 are read. On Linux a program that rewrites its own argument
  area (setproctitle, as Chromium's renderers do) can make `/proc/<pid>/cmdline` run on into what was the environment; only a process
  whose short name is a browser's is read, nothing of it is kept or logged but the three facts, and a helper is dropped by its `--type=`
  after the read, so the claim holds for the roots read, and the bytes past the arguments of a rewritten one are never used.
- **The agent's own process** is never reported as a browser, and Close refuses it, whatever its program is called (a kind or a Shell
  that runs `chromium` as its program): Close never stops the agent.
- **Measured** on an M-series Mac with a headless Chrome in the tree: the first scan, which reads the arguments, took 4.3 ms, and a scan
  after it 0.12 ms, with the tree walk included. A round on a machine with no browser reads no arguments at all.
- **Said again.** *Superseded 2026-12-25 (t-11594): the hub keeps them in `AgentSnapshot.browsers`, and where hub and node agree on
  `browser.seen.kept.v1` each is said once. What follows holds for an older hub or node.* The hub keeps no view of browsers, so the node says each browser still running again under its own `browser_id` every
  5 minutes (at most 4 per agent; every event is written to the node's log and the hub's store, so it is rare: 288 a day for one
  browser). A window opened after a browser started learns of it within that, and a window replaces what it holds by `browser_id`.
  A hub view (a field on the agent's snapshot) would show it at once; it is a schema change and waits for the maintainer. A browser gone is said once, and a window that missed it forgets the browser when its machine goes offline.
- **Close** ends the browser's own process first (a browser then closes its helpers), then the helpers still running, each only when its
  start time is the one read before. On macOS a live headless Chrome and its helpers ended this way, and the agent's shell stayed.
  A browser that is not the one named, or is no longer in the agent's tree, is `browser.gone`.
- **`devtools_port`** is said only while the browser is seen to listen there (t-12639). For `--remote-debugging-port=<N>` it is N when the
  browser's own process, or one it started (a `google-chrome` script starts the program), listens on N, so a wrong port, a flag forged
  in a joined command line or a port another process holds is not said. Puppeteer's default `=0` asks the system to choose: the node
  then takes the one port the browser's own process listens on (a process that listens on none or on several gets 0, never a guess).
  - A preview must reach that listener: Chrome told a port that another program holds on `127.0.0.1` listens on `::1` instead (seen on
    macOS, Chrome 159), so two agents' browsers can share 9222, and only the one a preview's own address order reaches is said. The other
    address is tried only until the port is said, with one loopback connection a look, so a shadowed browser costs the program on that
    address at most 12.
  - The port belongs to the process and its start time. It is checked every round (macOS, Chrome with 240 open files, release
    build: 8 µs at the median, 11 µs at p99) and dropped when that listener closes; a browser is
    looked for in 12 rounds only (about a minute), and anew after its port was dropped.
  - Measured on macOS (Chrome 159 listens on exactly its DevTools port) and on Linux (t-12128, below); Windows is not. With `=0` a
    single other listener would be taken for it, and a port can change hands between two rounds, so it stays a hint: View connects to
    it, reads `/json/version`, and shows nothing on any other answer. A browser whose port changes is sent again with the same `browser_id`.
- **`allow_origins`** (D3) is the value of `--remote-allow-origins=<list>` as given, from the arguments only; the last flag wins; 1 to
  256 visible ASCII characters, else empty (never cut). A window offers View only when the list holds `*`, comparing whole
  comma-separated tokens: the `Origin` a forward carries is the preview's, not the window's, so an exact origin never matches in practice: the preview's port is
  assigned when the person opens it, and no program can list it when it starts its browser. Not planned; reopen only for a real case. `*` lets any web page the person visits drive that browser's DevTools port: a window may offer View
  for it but never suggests that an agent start a browser that way.
- **Windows** reads the command line alone (`NtQueryInformationProcess` with `ProcessCommandLineInformation`, through a handle
  that may only query), split as a C program reads it (`CommandLineToArgvW`); the process environment block is never read (t-11594).
  A program named `chrome`, `msedge` or `firefox` is matched by its file name without `.exe`, case ignored.
- **Measured on Linux** (t-12128, gmktec, Ubuntu, 2026-12-21): Chrome for Testing 159.0.8154.6 and its headless shell of the same
  build (Playwright's chromium 1255), each started by an agent's shell with `--headless=new --remote-debugging-port=0
  --remote-allow-origins=*`, a temp profile and `about:blank`, 3 runs each. The measurement found two bugs, fixed in the same card:
  - Chrome's browser process rewrites `/proc/<pid>/cmdline` into one string, its arguments joined by spaces (one NUL), when it starts
    in a desktop session's environment (`DISPLAY`, `WAYLAND_DISPLAY`), adding switches of its own; with a bare environment it keeps them
    apart. The node read that one string as one argument, so it saw no flag: the browser was said as headed with no DevTools port and
    no allowed origins, and View was never offered. `classify` now splits that form, a Chromium program's single argument holding a
    space, for its flags.
  - Linux cuts a short name at 15 bytes, so the headless shell runs as `chrome-headless`; the name table had only a 16-byte form and
    the shell was never seen. Each name longer than 15 bytes is now listed with its 15-byte cut, and a test holds the table to it.
    The 16-character forms it had (`chrome-headless-`, `microsoft-edge-s`, and `google-chrome-sta`) stay: they are the comm macOS
    gives when `proc_name` falls back to it, for a process with no longer name.
  - A joined command line is one argument, cut at `MAX_ARG_BYTES`: the token that cut falls in may be a flag cut short
    (`--remote-debugging-port=92` of 9222), so it is dropped.

  With the fixes, every run said the browser once, headless, within 4.7 s, with the port Chrome wrote to its profile's
  `DevToolsActivePort` (the browser's own process listens on exactly that port), and Close ended it while the agent ran on. Chrome's
  sandbox cannot run there (Ubuntu's AppArmor refuses unprivileged user namespaces, "No usable sandbox!"), so these runs used
  `--no-sandbox`, as the repository's browser e2e does. The run is `crates/agora-node/tests/browser_notice.rs` with
  `AGORA_TEST_CHROME=<chrome>` (and `AGORA_TEST_CHROME_NO_SANDBOX=1` where the sandbox cannot run); without it that test is skipped.
  macOS is as it was: it names a process by `proc_name` and reads `KERN_PROCARGS2`, from which the macOS measurement above read
  Chrome 159's flags apart; the split applies only to a single argument holding a space (agent-12 reruns the platform tests there).
  Whether an explicit port is checked against a listener as well is a follow-up.

## Open questions for the maintainer (answered)

1. **(A)** A loopback link in any machine's terminal goes through Preview, including when the window runs on that same computer?
   (Proposed: yes, A1. One click either way, and the window cannot reliably tell that it runs on that machine.)
2. **(B)** Offer in the window and never open by itself? (Proposed: yes, B1.)
3. **`links.open_in` defaults to `window`**, so every open on every machine goes to the person, with `here` set per machine for the
   person's own computer? (Proposed: yes, after the maintainer's words. `auto` is the alternative: a window offer only where no
   graphical session is seen.)
4. **The macOS `open` shim:** install it, given that `open` is used for much more than browsers and only a single `http`/`https`
   argument is caught? (Proposed: yes.)
5. **Sign-in callbacks:** steps 1 and 2 now, the desktop app's local catcher (step 3) as its own later decision? (Proposed: yes.)
6. **(D):** the node says when a browser runs in an agent's tree, with Close (D2), and offers View through Preview where a DevTools
   port exists (D3, after it is measured)? Own screenshots or a virtual display (D4) not now? (Proposed: yes, yes, not now.)
7. **D5:** a Linux machine setting `agents.display = none`, off by default? (Proposed: not now. Revisit if D1 to D3 leave windows on
   remote screens.)
8. **The schema:** `OpenUrlOffered`, `OpenUrlTake`/`OpenUrlTaken`, `open_url.v1`, and for (D) `BrowserSeen`, `BrowserGone` and
   `BrowserClose`, with numbers given at the schema step. (Proposed: yes.)
