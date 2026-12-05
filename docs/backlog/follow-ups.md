# Follow-ups (from 2026-11-26)

Small leftovers, suspected bugs and flakes that used to be GitHub issues. From 2026-11-26 the repository keeps no open issues or pull
requests: work lands on `main`, and what is left is listed here or in the [roadmap](roadmap.md). An item is removed in the commit that
fixes it; one that needs a decision says **decision**, one that needs another machine says **win** or **mac**.

Sources: #1150 (the low-priority list from the 2026-11-23 reviews onward), #1125 and #895, all closed with a link here.

## Bugs and design gaps

- **Root adapter and ACP agents at their adapter process** (ADR-0158 point 2, t-2445). The node checks that only an agent's own
  process tree speaks on its mesh socket, but an adapter or ACP agent has no process root (`report_root` is `None`), so any process
  of the user still connects as one. Root them at the adapter process the node started, as terminal agents are rooted at their
  terminal's process, and check every shipped adapter's MCP chain on the three systems first.

- **Show the hub CA fingerprint in the browser's certificate viewer** ([Windows guides review, finding 1](../reviews/2026-12-04-guides-windows.md#findings)).
  The TLS handshake sends the hub certificate alone. Evaluate sending the CA as its issuer so the viewer can show the same fingerprint
  as `agora hub fingerprint`. Review the networking change separately.

- **A Restart announcement larger than the node's event cap can never be sent** (agora-86, 2026-12-04, found tracing the hub_link
  flake). On a resync the node states what is true now at the tail of its buffer. If that announcement (about 500 bytes per running
  agent) is larger than the event cap, it pushes itself out before it is sent: the link ends `Stale`, and each reconnect announces
  the same oversized set again, so the node never resyncs. Shown under a 16 KiB test cap with about 30 agents. Unreachable at the
  production cap (`EVENT_BUFFER_BYTES` = 64 MiB, about 120,000 running agents), so no fix now. If smaller caps are ever used, send
  the announcement before it can be evicted, or keep it out of the cap's eviction.
- **`agora hub takeover --accept-unknown-lag` goes once every supported hub sends its head** (ADR-0086 Amendment D item 5, t-2320,
  2026-12-05): F2403 is fixed for a standby following a hub of this build (the head comes on the stream, the lag is known); a copy
  kept against an older hub still has the interim and needs the flag. Remove the flag, its audit row and its words once the oldest
  supported hub offers `hub.replica.head.v1`.
- **Measure the standby's second fsync per events frame** (agora-ac's review of t-2320 step D, 92d64ca26, 2026-12-05): `stream_head`
  writes the `head` file durably after each committed frame, next to the frame's own SQLite commit. Keeping it durable is the safe
  side (a lost head with a newer committed position would understate the lag), but on a busy stream it may cap the standby's
  throughput. Measure frames/s with and without it in the takeover drill; if it costs, keep the head in the copy's database, in the
  same transaction as the events.
- **t-2547 hardening: `same_resend` keyed off the gated arms** (agent-192, 2026-12-05): the hub's `same_resend` (session.rs) treats a
  held bodyless row and a resend of the same producer/seq/at_ms whose body is an arm in `agora_protocol::gated_events::GATED` (and the
  reverse) as the same event, keyed off GATED rather than a hand list. Today no resend crosses links (each link resumes from the
  hub's own acked + 1), so this is insurance, with a test per gated arm.
- **The node's fork-path spawns hold its descriptors for milliseconds** (agent-86, 2026-12-04, measured on blackview at the live node's
  size: 120 MB resident, 35 threads). A spawn with a `pre_exec` forks, and the child holds copies of every descriptor of the node, flock'd
  locks and files open for writing included, until it execs: about 6.5 ms median, 13 to 14 ms p99, up to about 20 ms, against 0.3 ms
  for a plain spawn (git). The callers are the PTY start (fchdir, setsid, the terminal ioctl), landlock confinement, the L3 adapter
  start (`keep_only_standard_streams`), and update/doctor's tests. F2451 removed the exposure that failed in practice. The larger design:
  start them through posix_spawn attributes for setsid and the process group, where landlock and fchdir are the parts with no
  posix_spawn form. `end_with_parent` would double the window in the node (about 15 ms median), so it stays out of it.
- **A terminal agent's background jobs can outlive it** (agent-86, 2026-12-04, found while fixing F2453; **decision**). A held terminal
  (`HeldTerminal`, a PTY agent or a person's Shell) is ended by its process group only: `kill_and_reap` and `try_wait` have no session
  walk, unlike a pipe agent's (F2453). When a PTY session's leader ends, the kernel sends `SIGHUP` only to the terminal's foreground
  group (and `SIGHUP` with `SIGCONT` to a group left orphaned with a stopped member); a background job running in a group of its own (an
  interactive shell gives every job one), and any job started with `nohup`, `disown` or `setsid`, keeps running after the terminal
  ends. For an agent that is a process nobody can name any more; for a person's Shell it may be on purpose. Proposal (needs the
  maintainer's decision): agent terminals get the same session walk as pipe agents (killpg, then every process whose session is the
  leader's, while the leader is not collected), and a plain Shell terminal keeps today's behaviour, its jobs left to the person; a job
  that left the session (`setsid`) is never found either way. Not built.
- **An expired folder signature reads as an untrusted browser** (agent-86's audit of 96c65dee1, 2026-12-04, low, words only). The node answers
  every bad folder authorization, an expired one included (a browser clock far off), with `approval.signature_invalid`, and the start
  window shows "<machine> has to trust this browser once" for it, so a browser already trusted is told to be trusted. A refusal either way.
- **Flaky: `server::tests::takeover_tests::the_record_is_fetched_only_with_the_groups_tag_and_once_per_nonce`** (2026-12-04, seen
  once in a full `cargo test -p agora-hub` run at `--test-threads=4` while F2452 was tested): `assertion left == right failed` at
  `crates/agora-hub/src/server/tests.rs:3528`, left `Some([...the record's bytes...])`, right `None` (a fetch the test expected to be
  refused returned the record). It passed 3/3 alone and in the full rerun; unrelated to F2452. Find what a parallel test shares with it.
- **Flaky: the reviewed-input tests' synthetic agent once missed its 8 s composer deadline** (agent-182, 2026-12-05, t-2103 follow-up,
  **observe**): `synthetic agent never drew its composer` in `Fixture::terminal` (`crates/agora-node/src/control/bound_prompt/tests.rs`,
  about line 148), once in 30 runs of the agora-node lib test binary with `bound grants:: terminal::tests control::server
  --test-threads=4` on a loaded blackview. Not seen in the 12 + 5 runs that verified f1fb0c6b2. Leave it until a second sighting with
  the run's load; then decide between a longer deadline and finding what slows the fake agent's start.
- **Flaky: `git_config_cleanup::a_start_that_fails_after_the_file_was_written_leaves_none`** (agent-188, 2026-12-05, **observe**): seen
  once in a full `cargo test -p agora-node -p agora-mesh -p agora --test-threads=4` on a loaded blackview while 847c17312 was gated. It
  panicked at `crates/agora-node/tests/git_config_cleanup.rs:326` (an adapter running `/bin/sh -c "exit 1"` was expected to refuse
  `start`, but the start succeeded), then passed 3/3 alone. Likely the adapter's end racing its handshake under load. Leave it until a
  second sighting.
- **Flaky: `control_token::a_node_home_inside_a_folder_agents_may_write_refuses_to_start_a_confined_agent`** (agent-188, 2026-12-05,
  **observe**): seen once in a full agora-node run while blackview's /tmp tmpfs was nearly full (the user's temp quota hit EDQUOT at the
  same time). It panicked at `crates/agora-node/tests/control_token.rs:410` (the refusal it expected for a node home under /tmp did not
  come), then passed alone. Check whether a /tmp write failure turns the refusal into another error.
- **The hub ingests `AgentStarted` with any agent id** (F2452, 2026-12-04): a machine may announce an agent whose id is empty, over
  256 bytes, or holds a `/` or a control character; the board refuses such callers (and such a handoff receiver or joined owner), but the view still shows them.
- **Preview-list rows in Activity** (t-969, 2026-12-04, **observe**). On a disposable hub, a second machine coming online while a
  first listing reply was pending made the same browser send the first machine another `PreviewList`. Both requests had their own
  audit row. The window now keeps pending requests across machine-list changes. Pane reopens and socket reconnects after a
  completed lookup added zero rows. A new tab or page reload that restored Preview asked once per node. The original deployed
  cadence is still unconfirmed. Watch Activity after this build is served and identify the requesting client if it recurs.

- **Recover one damaged shared board** (t-942). A rejected saved board stays unavailable and the hub keeps its bytes. Provide an
  owner action to export that record for recovery and explicitly start a fresh board for the project without restoring the rest of the hub.

- **Legacy local board refresh cost** (ADR-0125 Amendment A, t-803, 2026-12-04). In an optimized Blackview fixture with 500
  cards and about 60 local board events/s, 1, 10 and 50 legacy windows each saw about 0.95 replacement snapshots/s and 60 KiB/s.
  At 50 windows the aggregate was 2.94 MiB/s and the hub thread used 4.35% of one core. The 50-window modern case used
  0.15 MiB/s and 2.19% of one core. Every window reached the same final state. The ignored fixture now also measures
  paced ingest at larger board sizes, framed traffic, and the time from accepting a batch to a window reaching its log position.
  At 2,000 cards and 50 measured modern windows, 78,000 events applied at 5,193/s with no drops. They received 280.1 MiB
  (18.6 MiB/s), and the slowest window's p95 catch-up delay was 22.4 ms. Peak fixture RSS was 101.9 MiB.
  At 4,095 cards, offering 5,200 events/s in 10 ms batches, all 50 measured windows caught up in both runs. Legacy applied
  4,527/s, carried 462.2 MiB, peaked at 358.4 MiB RSS, and had 1.245 s worst-window p95. Modern applied 4,959/s, carried
  278.5 MiB, peaked at 154.3 MiB RSS, and had 26.3 ms worst-window p95. Both rates fell below the
  [5,000 events/s target](../design/performance.md). At 1,000/s offered, the near-cap legacy fixture applied 874/s, kept all
  50 windows and peaked at 352.5 MiB. Both near-cap legacy process peaks exceed the 300 MB hub RSS threshold. The fixture
  shares two pinned Blackview cores across one hub runtime thread, an in-memory store, one producer, and its clients, including
  an additional modern reference. [Separate-process runs](../design/performance.md#hub-delivery-during-local-board-churn-t-803-2026-12-04)
  subsequently measured hub-only peaks of 90.2–166.6 MiB at these loads. Measure a longer soak and bandwidth-limited clients.

- **Legacy local-board streams drop subscribers near the hub throughput target** (t-803, 2026-12-04). At 2,000 cards and
  50 measured legacy windows the same fixture applied 5,175 events/s. The hub's 1,024-event subscriber queues dropped 34
  windows. Each server exited normally, and those clients saw a WebSocket reset. The largest replacement frame was 125,004
  bytes against the 1 MiB payload cap. All 34 resumed from their previous cursor after ingest stopped, received a snapshot at
  the final position, and matched the modern reference. The legacy windows received 224.4 MiB (14.7 MiB/s, excluding reconnect
  snapshots). The slowest surviving window's p95 catch-up delay was 1.08 s. Peak RSS for the whole fixture was 196.3 MiB.
  [The separate-process measurement](../design/performance.md#hub-delivery-during-local-board-churn-t-803-2026-12-04)
  also missed the 50-window delivery budget with modern clients. At 5,165 applied events/s the hub dropped all 50 raw-drain
  modern subscriptions, with reader CPU headroom and the hub below its RSS threshold. The 100-node modern run applied 4,548/s
  and dropped 47. Profile the hub's fan-out path and compare any change against these loads before tuning the queue or refresh cadence.

- **A resync can clear the legacy task retirement fences for the same node run** (t-962). If a startup event fell out of retained
  history, a full resync can send NodeOnline for the process that is already running. The hub clears that run's fences. The events
  skipped by the resync are outside replay.

- **ADR-0147 notices still skip narrow Codex and framed WrongStack panes** (w2, 2026-12-03).
  Codex 0.174 confirms a full single line in the framed composer at 100 and 120 columns (`2b3cbb2a6`). At 80 columns, the
  [wrapped capture](../../manifests/agents/fixtures/codex/wrapped_framed@80x24.screen) shows the 93-character notice needs a second
  row. The one-row reader still skips it before typing. WrongStack 1.7.35 leaves the terminal cursor at the far edge when its input
  box is empty, so the one-row preflight sees no space even in wider panes. Replays at 80, 100 and 120 columns also show each
  continuation carries box borders and sidebar characters (scratch evidence in `.temp_files/narrow-0147/wrongstack-{before-input,typed}@{80,100,120}x24.screen`).
  Supporting the framed box needs an engine design for reading the whole input across rows and measuring the input area independently
  of the terminal cursor before pasting. Keep the existing skip until that path can confirm the whole notice.
- **ADR-0147 notices may still miss a Claude Code box whose footer names no mode** (low, 2026-12-05, t-2311 review N1 by agent-192).
  t-2311 added the box with a shell running in the background (`⏵⏵ <mode> on · 1 shell · ↓ to manage`, `ready_shell.screen`). In
  the default permission mode the footer may show the shell count without `⏵⏵ … on`; such a box gets no notice (a miss, nothing is
  typed). Capture that screen from Claude Code (`claude` without a mode, `!sleep 300`, Ctrl+B) and add the rule if it differs.
- **A removed browser trusted again by hand acts, while the window tells it it never can** (mac/agent-40, t-937 RM-36, 0.3.52,
  2026-12-03). The owner removes browser B in the window. Then, on a machine, the owner runs `agora node trust <B's id> <B's old key>`
  by hand. B, still signed in with that key, starts agents from the window and answers approvals on that machine, and it survives a
  node restart; the device-trust log reads "revoke … remembered" then "endorse … device.revoked". The hub's own re-approval stays
  refused; the node honouring the owner's explicit hand trust is by design. But B's window says "its key can never be approved again
  … what they ask is refused", which is then untrue. Options: `agora node trust` warns, and asks again, when the key is one the owner
  removed (the node remembers the revocation); and/or the hint says "unless you trust it again by hand on a machine". To decide with
  the trust work; low (it needs the owner at the machine).
- **The direct terminal path, once a hub is used across a WAN** (M3.8, ADR-0023, 2026-12-03): measure the hairpin (window and node on
  one machine, the hub across a WAN, `scripts/browser-harness.mjs`'s remote mode with `scripts/perf-relay.mjs` or `perf-panes.mjs`)
  when a second machine far enough away is free; the estimate `2 × RTT + ~1 ms` passes the 16 ms budget beyond about 7 ms of round
  trip, and the direct path is built if the measured echo does.
- **Desktop zoom shortcuts** (t-967, 2026-12-04, **decision**). Windows/Linux need a shortcut that leaves terminal keys alone;
  the page would have to tell the shell whether a terminal has focus, under [ADR-0048](../adr/0048-desktop-app-is-a-thin-tauri-shell.md)
  (the remote page currently has one command). The macOS `Cmd+Shift+=` alias is also deferred: the native menu API gives each item
  one accelerator. macOS has `Cmd+=`, `Cmd+-` and `Cmd+0`; Windows/Linux have the View menu items.
- **Desktop: preview in the system browser needs a ticket the browser can redeem without a command line** (t-832 desktop audit,
  2026-12-03, **decision**). The preview's "Open in a new tab" opens nothing in the desktop app: its entry address carries the
  one-time ticket, and handing it to the system's opener would put it on a command line (other local users read `/proc/*/cmdline`)
  and in the browser's history (ADR-0088: never logged, the opener's only). A design is needed first.
- **Run the desktop app's links on each system** (t-832 desktop audit, 2026-12-03, **linux**, release checklist). The
  navigation and new-window rules (`apps/desktop/src-tauri/src/nav.rs`) are tested as a decision only; the mock runtime cannot
  drive the webview or the opener. On macOS (WKWebView), Windows (WebView2) and Linux (WebKitGTK), in the built app: a conversation's
  https link and a terminal link open in the system browser, a second click opens it again, the window itself never leaves the hub's
  page, the plugin frame still loads, and the preview pane still shows a forward where the system can show one. Done on macOS
  (2026-12-04, [review](../reviews/2026-12-03-desktop-macos.md#links-the-plugin-frame-and-the-preview-2026-12-04-fifth-run)), with the
  page's own clicks behind a locked screen. Done on Windows (2026-12-04 and 2026-12-05, in both themes,
  [review](../reviews/2026-12-04-desktop-windows.md#links-the-plugin-frame-and-the-preview-2026-12-05-second-run)), with real clicks
  on the links. Done on Linux (2026-12-05, in both themes, [review](../reviews/2026-12-05-desktop-linux.md)), with the page's own
  clicks carrying a user gesture: every row ok, the plugin frame after its fix (t-2295). Left: L1 to L4 and V2 of the
  [checklist](../reviews/2026-12-04-desktop-links-checklist.md) with real clicks by a person at a Linux desktop.
- **In Chrome a click within ~150–500 ms after a plugin frame stops being inert can be lost** (low, 2026-12-04, found by
  `scripts/e2e-plugin-actions.mjs`, `9c1a3a7e4`). A plugin's frame is inert until the person clicks into it; that first click puts it
  in use (`apps/web/src/plugins/PluginFrame.tsx`). Chromium runs the opaque frame in a process of its own and can drop the next click
  when it comes soon after: on the Mac (Chrome 158, headless), 6 of 36 clicks 150 ms after the first were lost and never arrived, and
  0 of 36 after 500 ms. In the later 20 runs of `9c1a3a7e4`, 21 of 60 such clicks had to be sent again. WebKit lost none. For a person,
  a quick second click on a plugin's button can do nothing. The t-2754 recheck on Chrome 158 lost 18 of 60 second clicks at 150 ms
  with no retries or DOM query between the clicks. The missed pointer sequence reached the iframe element in the parent document
  while the frame was already active. The plugin's button never received it. Keeping `inert` through the first click and then
  synchronously activating and focusing the frame reached 0 of 60 losses in two Chrome runs and one run at 6× CPU slowdown. A fresh
  Chrome build lost 3 of 60 and also missed a click in the action flow without retries. The same candidate reached 0 of 60 losses
  in macOS WebKit 27.2 with the real `PluginFrame` and loader under the hub's headers in a standalone fixture. The full demo fixture
  timed out before it could click there.
- **The desktop app shows no preview** (t-395, 2026-12-04, **mac**, to decide). The app reaches the hub through its own loopback
  tunnel, so the hub refuses every preview entry with `preview.unavailable` / `no_origin` (`docs/specs/preview.md`), and the pane tells
  the person to open Agora at its own address and port, which the app cannot do. The cause, with file and line, and the options
  (the app says previews open in the browser, recommended; the tunnel carries the preview ports; leave it) wait in
  [decisions](decisions.md) ("The desktop app shows no preview").
- **Dragging in the desktop app** (t-395, 2026-12-04, **win**, then every OS). The shell leaves Tauri's native drag-and-drop handler on
  (`dragDropEnabled` defaults to true). On Windows that handler is known to stop HTML5 drag and drop in the page, so moving a pane by
  dragging it (`apps/web/src/layout/Workspace.tsx`) may not work in the Windows app: to be checked there.
  - A file dropped on a terminal or a chat does nothing on any OS (the handler takes it, and nothing listens). What it should do is to
    decide: the terminal may be on another machine, so a local path is not always right.
- **A click on the desktop app's notification is still to be seen working on macOS** (t-395 F6, 2026-12-04, **mac**, a person,
  [review](../reviews/2026-12-03-desktop-macos.md)).
  - What happened: the notifications came, but a click left the app hidden, on the page it was on, twice; the shell's `clicked` never ran.
  - Cause, proven without a click: notify-rust 4.18.2's `wait_for_response` never waited for a notification without buttons, so the
    plugin's wait ended about 0.1 s after the notification came (reported as expired) and the click reached nobody.
  - Fix: the desktop app is on notify-rust 4.19.0, which waits for the click, also after the banner left (a probe still waited at 90 s).
    Each listed notification then keeps a wait, so the shell removes its earlier ones before it shows the next (cost in the review).
  - Still to be seen by a person on the Mac, in the rebuilt app with the app hidden: a click on the banner while it shows, and a click
    on the notification in Notification Center later. Both should bring the window forward and open that agent.
- **The hub has no cap across addresses on connections still opening** (t-832 HTTP audit, 2026-12-03). K16 caps each address
  (32 still opening, an IPv6 address by its /64; loopback and addresses signed in within 24 h exempt; threat model T111), but many
  addresses together can still hold the hub's descriptors (a 1024 soft limit when started by hand) while a flood lasts, each
  connection up to about 75 s (F880). Not decided: a global cap that spares the exempt addresses.
- **A single approval's words are not signed** (t-832 approvals audit, 2026-12-03, **decision**): ADR-0028 Amendment A (Proposed)
  binds the action and detail of a ONCE decision in `agora-approval-v2`, behind a node policy line. Waits for the maintainer.
- **The scripts' hub token is not listed** (t-832 session audit, 2026-12-03; K15). `agora hub token rotate` replaces it now (ending
  what used the old one); the list of where the owner is signed in still does not show it. Add a line for it there (when it was last
  replaced, and how to replace it), owner only.
- **Audit retention: routine rows are kept forever** (t-815 measurements, 2026-12-03, **decision**). On blackview's hub, 21.5 days
  held 288,754 audit rows (25 MB) against 126,275 events (17 MB); of the last day's 27,110 audit rows, 75 % were `TerminalInput`. Such
  a row holds no typed content (checked by agent-113 and agent-86: only `at_ms`, who, session handle, the action name, node, outcome,
  project, agent and the device columns; `Target::for_command` maps it to its terminal only). Nothing trims the audit or the event log,
  so `hub.db`, every export and step 4's standby copy (which carries the audit in full) grow about 2 MB a day together (0.75 GB a
  year). Decide: trim routine rows by age, or roll input up into one row per terminal and minute. The audit is append-only by trigger
  (ADR-0049) and step 4 builds a hash chain over it first (ADR-0086 Amendment B), so either way is a decision of its own.
- **Node-local board retention** (gmktec/agent-2's G020 (b) recheck, 2026-12-03). The shared board has per-project active and
  archive limits (ADR-0148). The node-local broker keeps every task. Decide whether to add a retention limit for node-local boards.
  The terminal client warns when its snapshot overflow limit or column page size leaves part of a board out of view.
- **Co-owners and the hub record** (ADR-0086 step 3, **decision**). Only the hub owner's own devices (the person `owner`) sign a hub
  record, for a publish or a takeover: machines mark only those as the owner's (`agora node trust --from-hub`), and a hub must not
  accept a record no machine would follow. Letting a co-owner (a person with the owner role) take over is a change to the machines'
  owner mark and needs an ADR. The same mark gates the default login (ADR-0149, t-832 F1): the node refuses a co-owner's devices there too, though the
  hub forwards an unscoped owner's request; a decision here covers both.
- **Windows PowerShell 5.1 in a confined agent: a decision for the person** (white/agent-73, 2026-12-03, t-817). It does not start
  confined ("Requested registry access is not allowed"), before t-817 and after: it reads the user's registry hive, which grants the
  user and `RESTRICTED`, not the agent's restricting SIDs. A confined Shell uses `cmd` meanwhile, and `agora doctor` says why. The
  choice: give the agent's SID read on the few `HKCU` keys PowerShell needs, measured key by key (it changes the user's own registry
  permissions, so it is the person's to allow), or keep `cmd`. PowerShell 7 (`pwsh`) is not measured.
- **Windows confinement: the logon SID's write grant still refuses a start** (white/agent-73, 2026-12-03, t-817). Amendment B, 4
  refuses a folder or socket the logon SID may write, because every confined token held it. Since t-817 (b) none does, so the
  refusal is stricter than needed; dropping it is a decision (`winconfine::refused_writers`).
- **A focus-stealing plugin once kept the safe-mode key from the window in Google Chrome 158** (mac, 2026-12-01): in
  `scripts/e2e-plugin-sandbox.mjs`'s stealer case (an inert frame calling `window.focus()` every 20 ms), Chrome 158 on macOS takes the
  keyboard only now and then and the window takes it back, so the frame is not stopped (`STEALS_STOPPED` is never reached). In one run
  of about ten, Control+Alt+Shift+S then did not open safe mode (`at /#/demo`, frame not stopped, `__keys` empty before the key). The
  script now judges "keeps the keyboard" over a second of samples; it passed 5 of 5 in Chrome and 3 of 3 in WebKit after that. If it
  comes back, count a steal on the key itself as well (a key reaching an inert frame).
- **`--data` given a mistyped folder that does not exist yet** (t-621, narrowed by t-673 and 2026-12-03): `agora node
  trust|untrust|enroll` refuse the Agora home given as `--data`, a file, and a folder that holds things but none of a node's files
  (`data.lock`, `trusted-devices`, `device-revocations`, `hub-link`), a link judged by its target. A missing folder is still made, as a
  data folder before its node's first start; the command then names the trust file it wrote there. Telling a mistyped new folder from
  a real one would need the node's configured data folder, which these commands do not know.
- **GitHub unconfirmed reviews and comments** (ADR-0143): an unknown review or comment still blocks further writes to the item.
  Find a provider receipt that uniquely attributes the attempt before marking it observed. Close and reopen can use the issue state.
- **A long first message may end as `typed` with Claude Code** (ADR-0145, t-602, 2026-12-01): Claude Code folds a long paste into a
  "[Pasted text …]" placeholder, so the `[[typed]]` check may not see the typed text in its input box, and Helper's first message is then
  left there unsent (`agent.blocked`, `reason = typed`). Measure against a real capture of a long first message (a human check, real
  agent); if it folds, the rule should accept the placeholder or the preset's message stay under the fold length.
- **The visual regression only reports in the by-hand CI** (2026-12-01): ubuntu-latest's fonts differ from the baseline machine's, so
  every screen differs there; the CI step is `continue-on-error` and keeps `apps/web/visual/diff`, and `scripts/local-ci.sh` on the
  baseline machine is the gate. To make CI a gate again, give the runner the same font set and Chromium flags and prove it green once.
- **Old project ids that held a remote's query** (G008, t-575, 2026-12-01): until 26e6aa54's release, a remote with a token in its query
  (`?private_token=…`) made it part of the project id, which reached the hub, its append-only event log and every window. Entries
  written before keep the old id and there is no scrub; the changelog tells the owner to revoke such a token. Whether the hub should
  offer a way to rewrite those entries is open.
- **Input behind other panes' output** (ADR-0022 "input beats output", `scripts/perf-panes.mjs` with `PERF_SPLIT`, design/performance.md
  "One key's way, timed at each point"): with a release build and five panes of one window flooding at 58 MB/s, a key's echo in a sixth
  pane is p50 24–31 ms, p95 60–83 ms in headless Chromium (t-567; the 42–59 ms of t-562 was mostly the debug build). Left: wire spikes of
  p95 18–37 ms that delay the command's answer as much (the key's way in; a hub-only trace points at the hub between reading the key from
  the window and writing it to the node), and the page drawing the echo a frame later while the others flood (not a backlog: the page's
  thread is 62 % idle). Cause of the spikes: CPU. While five panes flood, the node's threads run 4.1 CPU-s/s and wait 4.5 in the run
  queue, the hub's run 0.1 and wait 0.16–0.20 (schedstat); none of the queue changes helped (node reads first, node relay channel 8,
  hub drains 32 KiB per pass then reads first, a smaller window budget, the five panes' xterm work). Most of the node's CPU is its
  per-terminal emulator threads (`agora-terminal`, ~75 %), 27.8 ms per MB in all (the bare emulator path ~16, the node's terminal path
  ~21: `agora-bench` `node-terminal-throughput`); the floods write ~140 MB/s. Agents at nice 10 and all terminal threads at nice 10 did
  not help. Trimming what the node adds (batching what waits behind a piece) helped
  the bench and not the real path (t-569, not kept); a lower priority for quiet terminals cannot be undone on Linux without
  `RLIMIT_NICE`. Left as today's single-machine stress limit (performance.md); reopen if a faster emulator or a node on another machine
  than the browser changes the numbers.
- **Renderer stalls on Windows with several panes flooding** (design/performance.md "Many panes in a real browser", the Windows
  part, 2026-12-01): in headless Chromium on WHITE, four or six panes flooding give 4–8 main-thread stalls of 400–500 ms (frames
  p95 ~450 ms) that land on whatever runs (a minor GC, paint, layerize, an input event), and the echo while five panes flood is
  p95 1.1–1.2 s (Linux: no stall, p95 94 ms). Not the scale (the same at 100 %), not EcoQoS, and not the machine (a Node busy
  loop saw no gap over 48 ms meanwhile), and not headless: a headed Edge 158 with its GPU gives the same stalls and an echo p95 of
  1.2–1.8 s (t-512). (The quiet echo's constant 36 ms there is most likely perf-panes' phase lock, not Windows: performance.md's
  LAN section.) Interim (2026-12-02, that day's main, measurement only): the stalls reproduce (frames p95 414–505 ms, echo p95
  0.64–1.13 s). A trace shows the renderer main thread with ~450 ms of wall time and ~0 ms of CPU time, and the GPU, browser and
  network threads idle at the same moments; a thread poller shows Chromium threads in the Ready state (runnable, waiting for a CPU)
  for 150–1,086 ms while about 25 of the 32 logical CPUs ran the idle thread. Not a job CPU-rate cap (a run started outside every job
  stalls the same), not memory, not core parking. Every Chromium process ran at priority class BelowNormal, inherited from the node:
  the Windows logon task starts `agora supervise node` at Task Scheduler's default priority 7 (BelowNormal), and the node, `agora
  hold` and every agent and build under it inherit that. Left to do: the same run at Normal priority as the control; if the stalls
  follow the priority, the login service registers its task at Normal priority (`windows.rs`), with a doctor line if cheap.

- **Explicit `Users` entries on an elevated runner's folders** (t-783, CI run 46859972288): on the Windows runner (an elevated
  administrator) a test folder and its `.git`, created under a `target	mp` whose entries are all inherited, hold the volume's `Users`
  and `Everyone` entries as explicit copies by the time a confined start is refused (only `CREATOR OWNER` stays inherited), so
  `icacls /inheritance:r` keeps them and the retry is refused again. As a normal user on WHITE they stay inherited, also after
  replaying `change_acl_here`'s grant and revoke. `confined_git_commit` now removes them and resets the children, and the sandbox
  recipe says how; what makes them explicit (elevation, git, or the node's start) is not known yet.

- **Board handoffs and members** (**decision**, narrowed): a member now gets the hub board's `HandoffCreated` and `MessagePosted`
  (stamped `producer_id: "hub"`, hub-wide agent keys) when the sender is theirs, and for a handoff when both ends are, as the node's
  copies already did (ADR-0103's both-ends rule, applied to the hub's keys the way leases were). The maintainer may still narrow it:
  `HandoffCreated.summary` is shared-board task text, and a member otherwise sees no board (`TaskChanged` stays hidden).

- **ADR-0118: hooks on Windows, and Codex's hooks unchecked parts.** Claude Code's shipped manifest has `[hooks]` since 2026-11-30
  ([the note](../reviews/2026-11-30-claude-code-hooks-macos.md)) and Codex's since t-2321 (2026-12-05, `-c` arguments, one review per
  machine; ADR-0118 step 6). On Windows no hooks are given, for any agent, confined or not, until a check of how each tool runs a hook
  command there (its quoting is POSIX today, `agora_platform::HOOK_COMMANDS_POSIX`). Not checked for Codex: a run with a login on
  macOS, `PostToolUse` with a login, and Windows. Codex ignores an unknown hook event name without an error, so recheck the six names
  in `codex.toml` against a login run when Codex changes its hooks.
- **Agent names beyond the person's windows (decision).** ADR-0140 keeps a name given from the agent list the same on the person's
  devices (the `agent_names` settings value, opaque to the hub). Showing it in the terminal client and to other agents would need the
  hub to keep names as data it reads, which ADR-0140 left out.
- **ADR-0130 channel notices, the rest** (the hub and the owner's window are built): members' reads with access checked per page wait
  on members seeing the shared board at all (a scoped view holds no board today: its own decision); agents' reads through the board
  and the dispatcher half (decisions 2 and 3) need their exact messages approved first; a channel offered from older Team chat than the
  window's last 50 messages.
- **Shared items of a take-up without a ledger entry, residual** (narrowed 2026-12-01, t-576): a run taken up from the holder gets
  back what its start was given from the session ledger (`node.rs` `restore_given`), so the by-name prune of `prune_unknown` is reached
  only when its ledger entry is gone (an entry from a node before ADR-0122 step 3b, or a ledger lost or past its limits). Servers that
  name a secret are already held to the current version there: the launcher and the bridge refuse a binding whose hash is not the one in
  use (`plan_for`) and close one that stops being it (`instance_revoked`). What can keep an older version until the agent is launched
  again is only a plain server (no secret) or a skill whose name has a newer version in use. Telling those apart without the start's
  hashes would mean guessing from file times; not done.
- **Shared MCP servers for WrongStack** (ADR-0122 step 3b): a second `--mcp-config` does not add to the first, it replaces it (checked
  on gmktec, 2026-12-04, WrongStack 1.7.31, setup mode with no account, a scratch home and two stub stdio servers that mark their
  start: `--mcp-config A --mcp-config B` starts only B's, `B A` only A's, one file holding both starts both). So a `shared_flag` like
  Claude Code's would drop the agent's own `agora-mesh` server; it is not a manifest-only change. What would work: for a kind that
  takes one config, the node writes one file outside the worktree holding `agora-mesh` and the shared servers (shared secrets stay
  out of the worktree, as ADR-0122 keeps them) and passes only that one; a manifest key says so: ADR-0122 Amendment C (Proposed). (Codex
  gets them as `-c` overrides through `[mcp] server_flag` since 2026-12-01; no secret is on its command line.)
- **Hub CA for browsers, if ever** (narrowed after the guides steer people away from trusting the CA, T85): name constraints on the
  hub's CA itself would cut machines off when the leaf's names move, so it stays unconstrained. A second, browser-only CA constrained
  to the names of the moment (re-made when they change) is the shape that would fit; build it only if people keep asking to drop the
  warning without Tailscale.
- **Lowering confinement per project or kind** (ADR-0047 decision 1, decided 2026-11-30): `sandbox.project.<id>` and `sandbox.kind.<kind>`
  only raise the default, and no exemption lowers it; a policy file the node cannot read refuses every start (done). An agent the holder kept running from
  before a line raised its level stays as it was launched until its next launch (a running process cannot be confined later). The
  window cannot say so: no message carries an agent's confinement, and after a take-up not even the node knows the level a held run
  was launched with. Since t-577 the node's ledger records both levels and `agora agent list` says when a restart would confine a run
  more; the window needs two schema fields (the maintainer's OK):
  [design/confinement-restart-to-apply.md](../design/confinement-restart-to-apply.md).
- **Agent accounts, what the node-local step left** (ADR-0134, 2026-11-30): a confined agent with a chosen account is refused
  (`agent.account_unavailable`, `confined`): its folder sits in the node's data folder, where a write grant is never given (T86).
  Where the folders should go, the grant on each system, a rule against escaping through the account's own files, and the move are
  ADR-0134 Amendment A (Proposed, t-574). `status` is run on request, not cached.
- **Durable node handoff writes**: the node writes, syncs and prunes records while it holds the broker mutex. Measured 2026-11-30 on
  blackview (NVMe, load average 4, three runs of 1024 inserts of 30 KiB records): an insert (file and folder synced) takes 6-8 ms at
  p50 and p99 under 10 ms, but its worst was 0.35-1.1 s (a sync stall), during which every mesh call on that node waits; pruning a
  full store takes 27 ms, an idle prune under 0.2 ms. On a Mac (Apple Silicon, APFS, `F_FULLFSYNC`, load 2.5, mac/agent-40): 8 ms
  p50, about 10 ms p99, 13-27 ms worst, and 70 ms for a full prune. Deliveries are rare, so it stays for now. Moving the write out means dropping
  both locks around it (mesh before store is the order every path takes), with the id and its bytes reserved in the store and the
  number taken before the write; revisit if a slow disk (an SD card, a Windows machine with real-time scanning) shows stalls. On gmktec-ubuntu
  (NVMe, ext4, 2026-11-30; `handoff_store::tests::measure_insert_and_prune_times`, run with `--ignored --nocapture`): 12.5 ms p50,
  14-18 ms p99, at worst 35 ms idle, and with a loop writing and syncing 1.5 GB files beside it 12.6 ms p50, 49-52 ms p99, at worst
  68 ms; a full prune 24-37 ms. No stall of blackview's size there, so the write stays under the lock until one is seen again.
- **Fleet answer** (F182x, suspected, narrowed): two clones differing only in case on one older node get commands in the latest
  clone's spelling. (An offline machine's last `agents_running` beside no listed agents is the spec, now said in mesh-tools.md; a
  `Repo.GIT` remote folds on the case-insensitive hosts, ADR-0115, and stays exact elsewhere by design.)
- **The 3D Office in the macOS desktop app: camera input and the WebCrypto key** (t-634, mac/agent-40, 2026-12-01; **human** at the
  Mac): drag, wheel and arrow keys on the canvas, the project filter and flights between two buildings passed in Playwright WebKit and
  in Safari 27.2 (before/after pictures of the paused canvas), not yet in the desktop app's WKWebView, which needs someone at the Mac
  to answer the keychain prompt. The same run checks that prompt: after "Always Allow" the app still logged `Cannot store WebCrypto
  master key, error -60008`, so the key may not be kept and the next start may ask again.
- **Title rules** (#1204): the stale title after a denied or escaped approval and after Esc mid-turn is not captured (**human**: real
  captures).
- `prompt.prepare` has been shown in a real browser only refusing: the demo window has no hub, so it cannot type to an agent. Placing
  the text, the plugin line, Send held until the person comes, the read-to-end hold and the extra question are covered in jsdom
  (`pluginDraft.test.tsx`). Add a real-browser run against a hub with a structured fake agent (agora-ac's review of 18e26b43).
- Plugin actions (ADR-0114 Amendment B, T82) rest on `navigator.userActivation` in the engine. Before the release that ships them, run
  `scripts/e2e-plugin-gesture.mjs` and `scripts/e2e-plugin-actions.mjs` once in the desktop app's own webviews (WKWebView on macOS,
  WebView2 on Windows, WebKitGTK on Linux), not only in Playwright's builds (agora-ac's review of 7b0292c4). Done: the gesture
  proof in WKWebView (2026-11-30) and in WebView2 (2026-12-01, 14 runs of 16: the first two after the app first started failed the
  "click elsewhere" check, not seen again; `docs/ux/plugins.md`. That check then clicked through a locator, whose checks run script
  in the page first and gave Chrome's window activation before the click; since 2026-12-04 it clicks with the mouse only, which may
  have been the cause there too), and in WebKitGTK (2026-12-01, under the hub's frame policy once it
  named the page's own origin). Left: the actions script in all three, and a WebView2 run with the operating system's own input.
- **Plugin notices in the foreground macOS desktop window** (t-2322, 2026-12-05). Chromium confirmed that the notice appears without
  taking focus. The native WKWebView fixture drew three of four status segments and hid notices while the window reported itself
  hidden and unfocused. The foreground fixture timed out before it could verify the notice. Repeat the check in an active macOS
  desktop window using a synthetic plugin with `notice.show` granted.

- Holder link v1/v2 on Unix (ADR-0137 decision 3): a v3 node still takes an older holder, until the release that drops the fallback.
  Holders can live for a long time: mac's holder from the 0.3.40 era is still running (agora-ac, 2026-11-28). After the drop, the node
  refuses such a holder, and its agents are lost. No path moves running agents from an old holder to a new one. So the release that drops
  v1/v2 needs both:
  - a release note that says plainly the agents end: at a quiet moment before updating, `agora down --agents` stops them and the old
    holder. After `agora` starts the new holder, they resume from their sessions where the kind can resume. It is not lossless;
  - a `doctor` check that names a running holder older than v3.

- **The node's git in agent folders, what G019 left** (review of G019, 2026-12-02):
  - A change undone between the check before a command and the one after it (t-688 checks both) is not seen: a `.git`, `objects` or
    `refs` swapped for a link and back, or an alternates file written and removed, timed by the agent (inotify on its own `.git`).
    Closing it needs the Git folder held open (fd-based pinning) or git itself refusing links in its folder; record the decision.
  - Since F2410 (cd934136b, 2026-12-04) the node's work-tree reads (`status`, `diff`, the changed-file list, the removal checks, the
    ignored-file list) refuse a checked-out submodule whose Git data is not where git puts it (`submodules_contained`, before and after
    each read; the submodule list is cached by a hash of the index and listed from a private copy of the hashed bytes). Left:
    - a submodule `.git` or the index swapped and put back between the two checks (as above);
    - a process without the node's data folder (the command line), or an index over 64 MiB, lists the live index on every call and
      keeps nothing;
    - an untracked nested repository (`nest/.git` naming another Git folder) still makes `status`/`ls-files --others` open that
      folder's `HEAD`. The answer is only whether `nest/` is listed as one entry, a yes/no on "is there a repository there", never
      its contents;
    - the index read and hash on every status poll (+2.8 ms per poll for 4.6k files on blackview) still needs a Windows number
      (WHITE).
  - What a refused folder loses: a folder whose `.git` names a Git folder outside it (a submodule, a separate git dir), a linked
    worktree `git_dirs` cannot verify (a moved worktree with a stale back-pointer), or a Git folder with links inside (an old `repo`
    layout) is no longer read by the node at all: no changes, no log or status, and it cannot be added as a project
    (`discover_checkout` says it is not a repository). Allowing a verified superproject path for submodules would bring that case back.
- t-947 4b (replication): the table feed sends `settings` whole on any change (265 KB on blackview), and busy keys (task pickup outcomes,
  dispatch provenance, owed board notices) can change every 5 s round: up to about 53 KB/s to each standby on a busy hub. Sending only
  the changed keys needs a later schema item (an additive field or a new message meaning "replace only these keys"; today a
  non-append `ReplicaTable` replaces the whole table), with a digest per key prefix.
- t-2319 E1 (replication, agent-193's review of 34691bd63): a shared board record (`board.<project>`) over about 1 MiB stops the
  standby settings feed. `settings` is fed whole and split between rows only, so a row past `DEFAULT_MAX_PAYLOAD` makes
  `Frame::encode_into` refuse the `ReplicaTable` frame every round; nothing bounds a stored board below the frame
  (`MAX_BOARD_RESULT` bounds tool answers only).
- ADR-0142 Amendment B (t-948, 49f171137): the hub reads a kept release's files (`releases::read_bounded`) only as regular files of
  their own, checked without following a link before the open and again on the opened handle, but with a plain `open`: a link
  swapped in between the two is followed. That needs write access to the hub's private releases folder, so it is accepted for now
  (agent-113, 2026-12-04). Closing it means passing the platform's no-follow opener in, as `proxy::read_from` takes one.
- **Open question: can a Codex dialog appear after the empty composer, while the node types?** ([the framed composer audit](../reviews/2026-12-04-codex-framed-composer-audit.md),
  O3, 2026-12-04). ADR-0057 gates the Enter after typing (`[[typed]]` and `input_box`). The typing itself is gated by `[[ready]]` only
  when it starts. A Codex dialog that appeared between that check and the typing would take the typed letters as its keys. The worst case
  seen is the hook review's detail screen (`hook_review_detail`), where `t` trusts a hook, which can then run outside the sandbox, and
  any prompt holds a `t`. Whether any dialog can appear after the empty composer at Codex's start needs a real Codex startup (the
  maintainer can run one; tests stay synthetic). If one can, one remedy is for the node to check the screen again while it types.
- A limited device's signed action renews its trust before it is refused (agent-113, 2026-12-05, from the t-2104 review). In
  `agora-node` `grants.rs`, the directory, account, sign-in, update and other signed actions call `verify_device` (a use: an endorsed
  device's trust is renewed) and only then refuse a limited device (`auth.forbidden`). The bound-input path no longer does
  (`grants/bound_input.rs`, t-2104): it authenticates the refusal with `vouches` and renews nothing. Low: the device is trusted and
  signed the request; the same order would only stop a limited device's refused requests from keeping it trusted longer.
- A download install needs `/bin/cp` or `/usr/bin/cp` (`agora-platform` `unix.rs` `copy_in_child`, F2451). A system with neither
  (NixOS) fails with NotFound. Fallback: `posix_spawn` of the node's own copier. Low; no fix now (agent-113, 2026-12-04).
- **A divergent event ends the node's link with no code** ([the event resend audit](../reviews/2026-12-04-event-resend-audit.md), S5,
  2026-12-04). When the hub holds another event at a node's (producer, seq), the store's error ends the link and is only written to the
  hub's log (`node link ended: … store: divergent event …`). The node sees a dropped connection, redials and sends the same event again,
  forever, and the person is told nothing. The hub should answer with a stable error code that the node shows in its status and the
  doctor, and then the node should hold off. That needs a protocol decision, since an error frame on the uplink may be a schema matter.
  No path on `main` reaches the divergence today (the audit's R0).
- **Drop the twin suffix now that each agent shows its number?** (agent-191, 2026-12-05, t-2346, **decision**). Two agents of one kind
  and colour on a machine get a twin suffix in their name ("shell · rose 2"). Since 471f726f8 the window also shows each agent's number
  after its name, so such a row reads "shell · rose 2 #2". The name is shared by the window, the TUI and the mesh, so dropping the
  suffix in only one client would split them. If it goes, it goes everywhere at once.
- **ADR-0155 slices 2 and 3: carry-overs of the node writer** (t-2125, agent-113's conditions, 2026-12-05). Slice 1 keeps the team
  writer off (`local_board::TEAM_WRITER`): no review provenance is written, so boards stay at version 1. The switch turns on with
  `team.v1`, and then (1) the cards of a version 1 store count as held by every agent, once, so none of them can be reviewed by an
  agent; (2) the hub must give every task a join brings in unknown holders (S3(a)), not only review tasks; (3) a project with a team,
  a review link or Review off is not handed to the hub until the V2 join carries field 7 and field 15 (crash tests (a)–(d) of the
  transfer then); (4) the hub's board store keeps review provenance too (today a hub restart forgets holders, harmless while no hub
  board takes a review link); (5) the built-in role instructions (`crates/agora-mesh/roles/`) are English only: ADR-0155 ships them in
  en and tr, so the Turkish texts come with the slice that lists `team_role`.
- **`agora team`: the end-to-end test against the real writer** (t-2158, d29032ff8, 2026-12-05). The CLI sends TeamRoleSet and
  TeamUnbind with an empty target node (`writer_target()` in `crates/agora/src/teamcmd.rs`), so the hub has to route them to the
  writer itself (agent-188's hub slice of t-2125). Its tests stop at the `team.v1` fence. When that hub slice is on main: update the
  `writer_target()` comment, and add a test in `crates/agora/tests/team_cli.rs` that runs `lead`, `role`, `unbind` and `show` against
  a disposable hub and node with the writer on.
- **macOS: an owner opt-in to `open` and the clipboard for confined agents** (T16, 7d6e833b2, 2026-12-04, **decision**). A confined
  agent on macOS can no longer open an app, a file or a URL (`lsopen`) or use the pasteboard; a tool that prints the address and copying
  from its terminal in the window (OSC 52 included) still work. A policy line that gives both back to the owner's confined agents is not
  built; build it only if the maintainer wants it.

## Windows (**win**)

- **Home's example command uses a Unix path on Windows** ([Windows guides review](../reviews/2026-12-04-guides-windows.md#findings)).
  Show a Windows path in the first-run example on Windows.

- **A verbatim root empties the conversation list (t-2204).** ADR-0154's session reader builds its glob as `{home}/…/projects/*/*.jsonl`.
  In a verbatim Windows path (`\\?\C:\…`) `/` is part of a name, so when a person sets `HOME`, `USERPROFILE` or the node's data path in
  that form, the glob matches nothing and the list is empty (it fails closed: no wrong session is listed). Agora never sets one itself
  (the home is `HOME`/`USERPROFILE` as set, the node home `std::path::absolute`). Fix by splitting the glob on both separators or
  building it with `Path::join` when the root is verbatim.
- **A session's folder is compared case-sensitively on Windows (t-2204).** `session_list::same_folder` compares the folder a session
  recorded with the folder asked for component by component as written (it never looks the session's own folder up), so on Windows a
  session that recorded `d:\work` is not listed for `D:\Work`. de332e75b added the plain and verbatim spellings of the resolved folder;
  case folding of the recorded text is still open.
- **A CA before a takeover already overwritten is not repaired (t-2260).** Before the fix, a node that pinned the same takeover
  record more than once (it pins at every offer, and `reconcile` may pin from a CA read before an offer) wrote the new CA over
  `ca.pem.before-<epoch>`. The fix stops new overwrites; a link folder that already holds the new CA there keeps failing the
  proof-only notify of the old hub until the file is deleted 90 days on. `offer` still compares against the CA the process started
  with, so it pins again at every offer (now harmless): a follow-up can compare against the folder's current CA instead.
- **CI HKCU read by the confined token: a test fixture fault, hosted proof pending (t-1110).** On Windows runs `47406773627` and
  `47507288547`, the confined CMD printed only `HKCU-SOFTWARE-READ`. The test's script was `reg.cmd`, and a bare `reg` in it, run in
  its own folder, found the script itself before `reg.exe` wherever `NoDefaultCurrentDirectoryInExePath` is unset (as on the hosted
  runner; WHITE confirmed it without registry access). So `reg.exe` never ran there. The test now names its script `hkcu-probe.cmd`
  and calls `%SystemRoot%\System32\reg.exe`; the synthetic AccessCheck control passed on the hosted runner. Remove this item when a
  hosted Windows run passes `a_confined_agent_reads_no_key_of_the_users_registry`.

- **The standby e2e tests run on Unix only** (t-947 4e, agent-113's review): `crates/agora/tests/hub_standby_replica.rs` and
  `crates/agora/tests/hub_takeover_standby.rs` are `#![cfg(unix)]`, because their fake `systemctl` first on `PATH` keeps the real login
  service out of reach. They need a fake for the Windows logon task before they can run on WHITE.
- **Per-agent namespaces for confined agents, what is left** (ADR-0151, built 2026-12-04/05 by gmktec/agent-2: 487e1e776, 99232c354,
  da23c54b1, 6e9da580b): on a system that refuses unprivileged user namespaces (stock Ubuntu 24.04 and later without
  `sudo agora confinement enable-namespaces`, a kernel switch, a zero limit) confined agents still share `/dev/shm`, and
  `sandbox.write = /dev/pts` still opens every terminal of the user (`agora doctor` says which applies). Where namespaces apply, a program
  that opens a new pty's slave by its name is refused (F2423's residual). The machine's card does not show it (a schema field; a
  decision line). Measure on a real Ubuntu machine after the root step (the e2e script, `scripts/e2e-confined-namespaces.sh`).
- **ConPTY and Windows process review** (t-582, 2026-12-01, a static read; white/agent-73, see docs/reviews/2026-12-01-review-debt.md):
  (W1, a resize after the console was closed, W2, the process running before it was in its job, and W3, a bare program name looked up
  on the caller's PATH, W4, a kill that skipped the job once the root exited, and W6, a pipe's name left free after a failed
  connect, are fixed.) W5 (low, winproc.rs, `spawn_detached_with`): the empty input and the log are made inheritable for the one
  `CreateProcessW` call that lists them (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST` takes only inheritable handles), so a child that another
  thread starts through std in that same moment inherits them too: std serialises its own starts with a lock outside code cannot
  take. Both files are closed right after the call, so at most that child keeps them open. Not fixed (agent-113, 2026-12-01): closing
  it needs every start in the process to go through one lock of ours; worth revisiting only if Agora ever starts processes from many
  threads at once.
  Measured on WHITE (2026-12-04, `cargo test -p agora-platform --lib -- --ignored w5_inheritable_window --nocapture`, 93b0192e7):
  with detached starts back to back, 90% of the std children started meanwhile inherited the log (control without a start: 0 of
  5120). Inheritable copies made only around `CreateProcessW` gave 91%: the window is the call itself (1-20 ms per detached start),
  so only a process-wide start lock or a broker parent (ADR-level) would close it.

- **A confined Windows agent's npm package on a big tree** (agora-86's nit on the bare-program grant, 2026-12-01; option A, agent-113):
  a bare-named program's folder is now read on itself and its direct files only (no walk), and an npm shim's one package as a tree.
  Measured on WHITE (debug build), with 100,000 files in another package of the same `node_modules`: start 0.7 s and stop 0.02 s,
  against 19-41 s each for the inherited entry on the whole folder (`NO_PROPAGATE_INHERIT_ACE` does not avoid that walk: same times).
  Left:
  - the package's own tree is still walked at each start and stop. WHITE's global packages hold 2,000-20,000 files each, and one
    holds 152,000, which costs as the whole folder did. If that is too much before confinement is on by default: a lasting
    "program readers" SID in every agent's restricting list, given once (option B, needs an ADR-0050 amendment);
  - a program named by path in such a folder still gets its whole folder as a tree.

- **Node.js agents cannot spawn when confined** (was #895; ADR-0105). Cause in libuv's `src/win/pipe.c` (the server end of the stdio pipe
  is created with NULL security attributes). Filed upstream as libuv/libuv#5464 with a fix proposed in libuv/libuv#5467. Done when a
  Node.js release carrying the fix is verified confined on Windows (ADR-0105 decision 4); until then the docs say Node-based agents do not
  work confined on Windows. Bun 1.4.5 fails the same way (2026-12-01), so Bun-built agents (Claude Code, WrongStack, opencode) wait on a
  Bun release with the fix too. Node 26.13.0 does not have it yet.
- **Windows confinement with real agents** (M2.3, [review of 2026-12-01](../reviews/2026-12-01-windows-confinement-real-agents.md)): no
  shipped real kind works confined. Left besides the pipes above: a tool's home under the profile must be opened by the owner, and Codex's is refused
  with `label_failed`; msys (Claude Code's shell tool) and Windows PowerShell 5.1 do not start at Low integrity; an ended confined agent's
  view says only "Finished", with no reason. The [2026-12-04 option (b) recheck](../reviews/2026-12-01-windows-confinement-real-agents.md#2026-12-04-recheck-after-option-b-t-799)
  confirmed the PowerShell 5.1 registry and Git Bash/MSYS startup limits. The [2026-12-05 run without the profile](../reviews/2026-12-01-windows-confinement-real-agents.md#2026-12-05-real-kinds-at-current-main-without-the-profile-t-799)
  (t-799): with their homes in `sandbox.write`, Codex and Claude Code start confined and draw their first screens; a project or home on a
  data volume's default ACL is refused with `label_failed` (ADR-0050 Amendment B, decision 2: a decision, not a fix); Windows' own TLS
  (schannel) fails confined with `SEC_E_NO_CREDENTIALS` while plain HTTP works (cause in the token not narrowed down); Codex's sign-in
  menu is read as Idle (a screen rule). Signed-in agents and the real tool homes remain unmeasured.
- **Holder link G2:** widen `holder_link_write_bound`'s window if it ever flakes (none seen).
- **Shutdown-safe state:** a real log-off / `shutdown /r` run of #1231's session-end window (on hold until the maintainer says go).
- **Store PowerShell leaves the terminal's job** (unconfined terminals only): `pwsh` installed from the Store (WindowsApps, the default
  install) started in a terminal, and everything it starts, is outside that terminal's job object (WHITE 2026-11-27: `cmd` -> `pwsh` ->
  `claude`/`codex`, the job lists only `cmd`; Windows PowerShell 5.1 and `cmd` children are inside). So the job's limits (`make_job`:
  process memory, CPU time) do not reach them. A stop still ends them: closing the pseudoconsole ended `pwsh` + `claude` after 1.3 s and
  `pwsh` + the `codex` tree after 23 ms.
  - **Rechecked 2026-12-04** (probe `store_pwsh_job_probe`, conpty.rs, a terminal of its own; PowerShell 7.7.0.0): the same escape, and
    ending the terminal's job leaves `pwsh` and its `ping` running. Starting the package's real `pwsh.exe` by its path, no alias, escapes
    alike: any start of a packaged program activates its package, so resolving the alias would not help. Our job never sets
    `BREAKAWAY_OK`; the escape is Windows' package activation.
  - **Confinement is unaffected:** in a confined terminal Store `pwsh` does not start at all ("not recognized" through the alias, "Access
    is denied" through the path), so no confined process lands in the package's job.
  - **Why** (probe on WHITE 2026-11-27, PowerShell 7.7 from the Store):
    - `pwsh` on `PATH` is an App Execution Alias (reparse tag `0x8000001B`).
    - Starting it activates the package: the process runs from `C:\Program Files\WindowsApps\…\pwsh.exe`, shows the shell as its
      parent, and is in a job of its own, not the terminal's (`IsProcessInJob`: ours false, any true).
    - What `pwsh` then starts breaks away into **no job at all** (any false). Terminating the terminal's job leaves `pwsh` running.
  - **What can hold them, after the fact:**
    - `AssignProcessToJobObject(terminal job, pwsh)` fails with error 5: a process already in a job joins only an empty job or one in its
      own job tree.
    - A **fresh empty job** does take `pwsh`, nested under the package's job.
    - A child in no job joins the terminal's job directly.
    - Children `pwsh` starts after that are again in no job, so holding them needs a repeated sweep: per terminal, every descendant of
      the shell found outside its job goes into it, and a process already in another job goes into a fresh empty job with the same limits
      and kill-on-close.
    - Anything started and ended between two sweeps, or orphaned by an ended parent, is missed.
  - **Options left** (no code change for now, agent-113 2026-12-04): build that sweep (with the 1 s process snapshot `foreground_pid`
    already reads; it misses what starts and ends between two sweeps), or keep the gap documented as a limit of the job on Windows
    (`design/resource-limits.md` says so, and `agora doctor` notes a Store alias first on `PATH` for `pwsh`: `store-alias`).
- **Performance budgets missed on Windows 11** (ADR-0022, tracked, not relaxed): the node's first start after a boot, 2 760 ms against
  200 ms (warm it is 65–79 ms since 2026-11-30, `docs/design/performance.md`; the first start after a boot needs a reboot to measure
  again); keystroke → echo p95 18.21 / 17.45 ms against 16 ms: conhost's own paint throttle (measured alone on WHITE 2026-12-04,
  `cargo test -p agora-platform --lib -- --ignored conpty_echo_latency --nocapture`, a90fa4273). An echo takes 0.1 ms unless conhost
  painted within the last ~15.6 ms; with a fixed gap of 2/8/14/40 ms between keys it waits 13.0/7.0/1.2/0.1 ms (p50). Agora's reader
  adds ~0.1 ms, and timeBeginPeriod(1) in the node changes nothing (per-process resolution; conhost is another process). Option, not
  a task: a bundled conhost (OpenConsole.exe) would need its own measurement and an ADR.

## Previews (ADR-0088)

- The hub relay carries `Origin` unchanged and rewrites `Host` to `localhost:<port>` (the maintainer, ADR-0088 Amendment A point 8).
  A TLS-terminating reverse proxy on the loopback in front of a hub is not recognised by the node's probe (it shows its own
  certificate); its owner can deny that port (`preview.denied_ports`), but nothing refuses it by itself.
- If members ever get preview commands (today `command_allowed` refuses every `Preview*` command to a member), the node's
  `PreviewList` and `PreviewClose { all }` must filter by the signing device: their answers name every forward (review of 7f16c518).
- A local client that reads its control connection slowly still holds that connection's other streams while a preview send waits; the
  hub link avoids it with a local connection per preview connection.
- **Hub step 3, left:** `PreviewSuggested` reaches the owner and, since 2026-11-30, the person who started the agent from a window
  (point 7; the hub remembers starters in memory only, the last 4096, so after a hub restart a suggestion goes to the owner alone until
  the agent is started again; an agent started on the node itself or by another agent has no starter but the owner); the keystroke round trip under a preview was measured on
  loopback only (`crates/agora-hub/tests/preview_priority.rs`: p95 2.8 ms at 1.9 GB/s toward the node); over a slow link the kernel's
  send buffer can still hold preview bytes ahead of a command (bounded by the credit windows): measure on a real remote node and, if
  needed, cap the link's send buffer or pace preview frames.
- The default budgets are "no limit" for the rate and the forward's total (only the chunk, the window and the connection caps hold):
  choose real defaults once previews run against real dev servers.

## OS shutdown notices (**decision**)

- A macOS power-off notice, so the node writes its state before anything is signalled, as Linux's logind delay lock does since K19
  (`agora_platform::watch_os_shutdown`, docs/architecture.md "Shutdown and reboot").

- **The window's "not installed" reason does not name the node's PATH** (#1262 part 2, 2026-12-03). `install_dirs` (WrongStack's
  `~/.wrongstack/bin`) and the `agora service install` warning cover the reported case, and `agora doctor` now finds programs as the
  node does. But the start window and Settings → Agents still say only "cannot find the program on PATH", and the CLI's doctor runs
  with the shell's PATH, not the node's. Showing the node's own PATH, or "found in a folder not on it", needs a field in the kinds
  answer (`AgentKinds`): a schema decision.


## Flaky tests (fix with a proof)

- **`apps/web`: a full `vitest run` ends with 2 unhandled `ReferenceError: window is not defined`** (gmktec/agent-22, 2026-12-05,
  **observe**), attributed to `src/components/filesView.test.tsx`: React's scheduler (`performWorkUntilDeadline`) runs after that file's
  jsdom was torn down. All 3236 tests pass, but vitest exits 1. The file alone passes 2/2. Likely a render left pending when a test ends
  (a root not unmounted, or an update outside `act`).
- WHITE only, in a full parallel run (t-2154, 2026-12-05): in `cargo test -p agora-hub` (also with `-p agora-node -p agora`), the four
  `standby_copy` tests failed in two of two runs: `a_copy_never_holds_a_producers_number_past_its_own_events`,
  `the_true_hubs_chain_follows_and_a_gap_does_not` and `a_hub_restored_from_an_older_export_is_refused_once_its_chain_diverges` with
  "no such table: producers" or "no such table: audit_chain", and `a_copy_opened_where_there_is_none_makes_no_file_until_a_snapshot`
  with "the snapshot is the copy's file". In the same run, `start_attach_stop_from_the_command_line` (`crates/agora/tests/cli.rs`) lost
  the first letter of its typed `stty size` (the shell ran `tty size`). Each passes alone, 3 of 3. Both look like timing under load (the
  copy's snapshot arriving after the test's quiet wait; a key sent before the shell reads input), not a code change; fix with a proof if
  it shows on another machine or in CI. The WHITE workspace run for t-2570 (`ad3802971001`, `cargo test --locked --workspace
  --no-fail-fast`) saw the same four `standby_copy` failures. Each passed all three exact-test reruns from that build.
- `crates/agora-node/tests/agent_spawn.rs:1538` `a_helper_acts_without_asking_only_when_the_signed_decision_names_it`: the signed
  decision's resolve answered `protocol.invalid_message {field: approval_id}` (the request had left the queue) once in a full local
  `cargo test -p agora-node` on blackview (2026-12-04, 2a27afea4's tree, 4 test threads); 3 of 3 alone, the file 21/21, the next full
  run green. Mechanism proven (agora-86, by injection: the parent probe killed after the refused signatures gives exactly this, with
  `AgentExited` then `ApprovalResolved {approved: false}` then a new `AgentStarted`): the parent exits, so its waiting start is withdrawn
  (ADR-0057, `daemon/node.rs`, a crash the supervisor restarts included), so the decision finds no request and is refused; product as
  built. Why the parent exited is still open; not reproduced in 63 runs (loaded whole file, 8 single runs in parallel). On a failed
  decision the test now prints the node's events for the request and the parent (its exit code, a restart) and what still waits. If
  the exit code is 0, the candidate is the fake probe ending on a stdin read error (`read_line` fails on a non-UTF-8 byte): read stdin
  as bytes there.
- `crates/agora/tests/front_door.rs:1356` `a_stop_that_reaches_the_node_twice_at_once_still_stops_it_cleanly` (blackview,
  2026-12-05, agent-113): failed once in a `cargo test --workspace` run beside the local-ci browser steps (machine loaded, about
  1 GB free memory), on 471f726f8 plus t-2305; 3 of 3 alone, and the full local-ci workspace run on 789db3b82 passed it. Cause
  unknown; rerun it under load (many threads, a concurrent browser) to find the race before changing it.
- `crates/agora/tests/helper_signin.rs` `a_sign_in_on_the_agents_terminal_reaches_nothing_agora_keeps` (blackview, 2026-12-02,
  t-805): the first combined Cargo run stopped at `Running tests/helper_signin.rs` / `running 1 test`, with shell exit status
  `143` and no assertion or test result. The isolated retry passed in 21.94 s and the next CLI suite reached a pass for this test
  in 17.01 s. The source of the interruption is unknown.


- `scripts/e2e-plugin-gesture.mjs --engine webkit` on macOS (Playwright WebKit, mac/agent-40, 2026-12-01, on the frame-origin
  policy of 8083277c): 1 of 3 runs had timing misses, which the script before 8083277c shows too; the sandbox checks passed 45/45.

- `crates/agora-node/tests/agent_spawn.rs:639` `a_decision_as_the_request_is_made_finds_it_and_frees_the_caller`: "the start did not
  reach the approval queue: Timeout" (its 30 s wait on `pause_next_filing`) once on Ubuntu CI (run on 0fbbe5ab, a test-only change in
  the agora crate). Not the decision's slot release (the test reads the reply only after the decision returned; a 3 s pause after
  the outcome in `Spawner::decided` still passes). The test now says which start, whether the parent still runs and what the call
  answered; read that on the next red run.

- `crates/agora-node/tests/supervisor.rs` `a_program_started_by_hand_in_a_plain_terminal_is_read_with_its_kinds_rules`: "the
  renamed program never finished" (its 20 s wait for "Done.") once on Ubuntu CI (run on 60ff6f5e). Suspected, not proven: the program
  copied just before was busy (ETXTBSY) when the shell ran it. The test now waits until both copies start and prints the screen when
  it times out; remove this entry if it stays green, or read the screen if it fails again.

- `crates/agora/tests/hold_node.rs` `a_reattached_idle_agent_is_idle_not_unknown_even_when_its_screen_says_nothing`: "timed out waiting
  for the idle state" (the 20 s `wait_for`) once on Windows CI (run on 1aa60f2e, a test-only change to another test), after passing on
  the four Windows runs before it. Its agent is a PowerShell one-liner; a slow PowerShell start on a loaded runner is the likely cause.
  It failed before any node restart; 5 of 5 alone on WHITE (3 s each), the other 15 hold_node tests passed in that run. The failure
  now prints the state and the screen (dd5e0ef8); read them before widening the wait.

- `apps/web` e2e "The same plugin sandbox checks under WebKit": `a plugin taking the focus while not in use cannot keep it` failed once
  on CI run 46261157676 (88840a0c, a node-only commit): `stopped: ""; frames left 1`. Again on run 46306576945 (97e05651, a test-only
  commit), the same words. On gmktec-ubuntu (t-2728, 2026-12-05, Playwright 1.64.0 and WebKit 27.2 WPE, web build from `40a3b2c1b`),
  sandbox passed 46/46, gesture 15/15, and actions 21/21. In the full run and an isolated repeat, the frame held the keyboard in 0 of
  20 samples and the shortcut opened `/?safe#/demo`. The two CI failures remain open.
  The gmktec-ubuntu Chromium failures on 2026-12-01 were reproduced with the assertion from `02fbc08a` (t-2271, 2026-12-05).
  That assertion required every Chromium run to stop the frame, even when the safe-mode shortcut worked. On Chromium 159.0.8154.6
  the old check failed with one frame still mounted and the shortcut at `/?safe#/demo`. With `c0bc66fe9`'s assertion, the same browser
  passed all 46 checks: the frame held the keyboard in 0 of 20 samples, and the shortcut opened safe mode. The old assertion already
  allowed the frame to stay mounted on WebKit.

- `crates/agora/tests/front_door.rs:330` `status_says_not_connected_while_the_hub_refuses_the_node` failed once on Windows CI (run on
  d9f36145, a doc-comment-only commit): "The node could not leave the job of the terminal that started it … did not start within 20 s".
  Again on Windows CI (run on d9f36145, a docs-only commit): "The node did not start within 20 s", after its note that it could not leave the terminal's job.
  The first failed 15 s after the suite began, before the 20 s wait could run out, and no "could not start" line followed: the spawn
  worked and the lock's process (the supervisor) was seen ended. Candidates: the supervisor missing the 5 s `HANDOFF` for the front
  door's lock write, a refusal by the node child, or a binding failure under CI's job; each leaves a line in `node.log`. The front
  door tests now print `logs/` when a start fails: read it on the next sighting before changing anything. Passes 11/11 on WHITE.

- `tests/self_report.rs:103` (both hook-report tests: agent-1 did not reach the wanted state within the 40 s wait), once in a full
  local `cargo test -p agora` run on blackview (2026-11-29, load average about 7, right after `npm run build` in `apps/web`), passing
  alone after. (The same run's `plugin_kit.rs` scaffold mismatch is not the web build: `tsc -p plugins` has `noEmit` and Vite does not
  touch `plugins/`, so a starter file was edited in the shared checkout between the build and the test; never seen elsewhere.)

- `tests/self_report.rs:281` `a_question_on_screen_replaces_a_hook_working_at_once`: the screen said `Unknown` before `Blocked`
  (`seen` was `[(Unknown, false), (Blocked, false)]`), once in a full local `cargo test -p agora-node` run (2026-11-30, alongside
  other cargo work); passed five times alone after. Not a tick that read the screen before the question was drawn: while the hook's
  working holds, a screen with no opinion changes nothing and sends no event (`Agent::screen_over_hook`), and every run has such ticks
  during its `sleep 1`. In this test only a node fact sends `(Unknown, false)`: the program exiting non-zero and being restarted. No
  repro on gmktec-ubuntu (2026-11-30: 60 runs, 12 at a time; 96 runs of the file, 16 at a time beside 20 busy loops). The failure
  now prints every event (exit, restart) as well; read that on the next sighting.

- CI run 46218523033 on 2ad100e4 (a TUI-only commit), once: `agora-node` `tests/agent_spawn.rs`
  `a_helper_acts_without_asking_only_when_the_signed_decision_names_it` on Ubuntu (line 1450: `agent.not_found` where
  `agent.option_invalid` was expected, the first `agent_start` right after the parent's launch; the same family as the
  `agent.not_found` races below). No repro on gmktec-ubuntu (2026-11-30): the whole of `agent_spawn.rs` 24 times, 6 at a time beside
  12 busy loops, all green.

- `hub_streams::a_negotiated_handoff_returns_one_receipt_and_rejects_a_different_run` (tests/hub_streams.rs, the inbox count `== 1`):
  1 in 1 full `agora-node` run on blackview on 2026-11-29. Not a late write: the receipt is answered only after the record is stored
  and published under the mesh lock. No repro on 2026-11-30 (64 runs alone, 8 at a time; 24 runs of the whole file, 4 at a time). Left:
  the run hook binding the inbox again (the shell ended, or another run). The failure now prints the files and the shell's events.

- A start through `systemd-run --user --scope` that fails at once leaves the agent not running until its restart; it bit two tests
  (6f40e075b, 343d16c62, the second being `agent_spawn.rs` `a_decision_handled_as_the_node_stops_starts_no_helper`). If CI runners see it
  often, the supervisor could retry such a start once, without `systemd-run`, before counting it a restart.

- `crates/agora/tests/hub_dial.rs` `a_clients_terminal_is_relayed_through_the_hub_with_input_and_close`: 1 in 1 full
  `agora-platform` + `agora-node` + `agora` run on WHITE (Windows, 2026-11-28, 19094f5d + the M2.6 Hello/watch fix, 6 jobs), then 3 of
  3 alone and the whole file 37/37. Not looked into yet.

- `crates/agora-node/tests/detection_gate.rs` `a_flickering_screen_is_said_idle_once_under_the_gate`: 1 in 2 full `agora-platform` +
  `agora-node` + `agora` runs on WHITE (Windows, 2026-11-28, the M2.6 link version 3 branch, 6 jobs; 11.4 s against 7.8 s alone), then 3 of
  3 alone and passing in the next full run; on the Mac once in the 0.3.54 gate's full workspace run (2026-12-04), where the ungated
  control saw `[working, idle]`, missing all seven glimpses of the box. Cause found for the control: a glimpse was 150 ms, and the
  node's screen check backs off while the screen stays the same (`agora-adapters/src/pacer.rs`: 100 ms, 200 ms after four alike
  checks), so a tick stretched by a loaded machine skips it (about 2 to 6% in a model of the pacing with stretched ticks; 26 runs on
  the Mac, under load and 16 at once, did not show it). Glimpses are now 350 ms (still under the gate's 600 ms), 0% in the same model.
  Which assertion failed on WHITE was not kept: if it fails again, note it. A second `idle` for the gated agent would mean a 350 ms
  frame outlasted 600 ms (a fake-agent sleep stretched by 250 ms or more).

- **Terminal history can lose a row on resize re-subscription** (ADR-0100, t-682 and t-689, parked 2026-12-02).
  The PTY probe in `crates/agora-tui/tests/history_replay.rs` clears the display with ED 2 on SIGWINCH. The node moves the old
  screen into history. If the TUI re-subscribes after that clear, it reads the new repaint with zero history and misses the raw
  clear that would add the row locally. On macOS, the probe's `sleep 0.45`–`0.55` reproduced the gap in 5 of 36 runs.
  On Linux at `5bdcabbb`, `sleep 0.50` with numbered redraws and a wait for the node's second redraw *before* feeding the pane
  reproduced it twice. The node's history ended in `probe redrawn 1` and the pane's ended in `probe ready`.

  Keeping the stream fixes the missed raw clear but can leave a shell's screen, cursor, and history out of sync. The node's
  repaint positions each row independently, losing soft wraps. A real shell's three-row logical line present at the 60-column
  repaint disagreed at 90 and 45 columns. A screen-only refresh after draining fixes the visible screen and cursor but retains
  the differing history. Draining first also leaves a gap. In 40 of 40 gated trials on Linux an ED 2 written after a quiet
  drain was queued on the old stream but missed by the pane. The clear was visible at the node 97–138 µs after drain, and
  the direct local snapshot returned at 204–279 µs. Those intervals exclude the relay and are observations, not timing bounds.

  Carrying wraps only within the repaint is insufficient. At 10×5, feed `hard line\r\n0123456789abcdefghijABCDEFGHIJklmnopqrstKLMNOPQRSTend`.
  The newest history row contains `0123456789` and continues onto the screen. The kind 4 replay in
  `crates/agora-node/src/history.rs` restores the text but ends without that wrap. Even a contiguous autowrap repaint that
  restores all live rows and the cursor leaves `0123456789` separate when widened to 20. The node joins it to `abcdefghij`.
  With scroll margins 1–3 on a five-row screen, writing `0123456789X` from column 1 of row 5 gives Alacritty a wrap on row 5
  with no following row. Chromium xterm marks row 5 as a continuation of row 4 for the same bytes. Capture side is
  `Repaint::capture` in `crates/agora-node/src/terminal.rs`. Revisit in an ADR-0100 amendment for stream position and replay,
  wrap-preserving history at the kind 4/live boundary, and the cross-emulator limit.

- Windows `control.rs` timing: one more test seen on 0.3.40's main runs, name not recorded (the stuck-write test's 5 s budget is
  now 20 s).
- t-601 B (deferred): a node that was cut off (`link.unreachable`, macOS Local Network) could say so when it links again (the outage's
  code and length), so the window can explain a past gap. A new hello field or event: ADR and schema first. Low value once the link is
  back; the window's hint (below) covers the time it matters.
- t-601: the window's Local Network hint (a Mac out of reach after `restarting` into an update) needs that stage seen live. A window
  opened or reloaded after the restart shows the plain Offline card: the hub keeps no update progress in its projection or `Snapshot`.
  No protocol for it until it is needed.
- M7.8 (2026-12-02): the first real update of each OS from a published release, through the window, once the release after 0.3.50 is
  cut (the rehearsal used test keys and loopback): on macOS whether an ad hoc program swapped in asks for Local Network again on a LAN
  hub address; a put-back is reported only by programs from that release on.
- `scripts/e2e-node-update*` (white's Windows run, 2026-12-02): the build script assumes `apps/web/node_modules` and a prior
  `npm run gen` in the clone; on Windows the rehearsal's temp folder follows `TEMP`/`TMP` (`os.tmpdir()`), not `TMPDIR`; the pick of
  the machine by name in the start dialog swallows a miss (`.catch`) and should fail the run instead.
- t-601 (agora-ac's review of N3b-2): a stop request during the supervisor's 60 s wait for a new release to start leaves that release
  in place unverified, and the next supervisor start clears the hand-off; a broken release could then crash-loop with no put-back.
  Keep the hand-off when stopped mid-wait and let the next start finish the started check.
