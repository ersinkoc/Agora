# Follow-ups (from 2026-11-26)

Small leftovers, suspected bugs and flakes that used to be GitHub issues. From 2026-11-26 the repository keeps no open issues or pull
requests: work lands on `main`, and what is left is listed here or in the [roadmap](roadmap.md). An item is removed in the commit that
fixes it; one that needs a decision says **decision**, one that needs another machine says **win** or **mac**.

Sources: #1150 (the low-priority list from the 2026-11-23 reviews onward), #1125 and #895, all closed with a link here.

## Bugs and design gaps

- **The hub CLI's direct writers are not semi-synchronous** (t-947 4d-3, 2026-12-04): `agora hub user add|role|remove`, `agora hub user
  grant|revoke` and `agora hub devices forget` write hub.db directly, so a standby gets the change at the next feed round (at most 4 s)
  and the command does not wait for it (threat model T109). Make the CLI ask the running hub to flush and wait (as
  `server::replica::after_standby` does), or route these through the hub's own commands.
- **A resent event whose number the hub already holds** (t-947 4f, 2026-12-04): after a takeover, a `UNIQUE (producer, seq)` hit ends the
  machine's link as an error. Treating it as a duplicate only when the stored row is byte-identical (and keeping the error otherwise,
  since the same number with other content is a real divergence) would let a link go on; not needed while `producers` stays right
  (0bfe7aae9).
- **Preview-list rows in Activity** (t-969, 2026-12-04, **observe**). The current web caller (`apps/web/src/app/usePreviews.ts`)
  waits until the Preview pane is shown and remembers requested machines; its test covers repeated views without new requests.
  No periodic `PreviewList` timer was found there. Watch Activity after this build is served to check whether rows still recur every
  few seconds, and identify the requesting client or reconnect pattern before changing polling or audit behavior. The live cause is
  unconfirmed.

- **Recover one damaged shared board** (t-942). A rejected saved board stays unavailable and the hub keeps its bytes. Provide an
  owner action to export that record for recovery and explicitly start a fresh board for the project without restoring the rest of the hub.

- **Legacy local board refresh cost** (ADR-0125 Amendment A, t-803, 2026-12-04). Repeated local task upserts and removals can
  cause one full snapshot per older window per second. The hub groups removals in a bounded interval. A per-window byte budget
  or a longer interval may be needed when many older windows are open.

- **Archiving frees space for board promotion** (ADR-0125 Amendment A, t-803). A shared board at the 500-task promotion
  limit counts Done cards and cannot receive another board. Use
  [ADR-0148 task archiving](../adr/0148-people-shape-the-board-and-agents-can-give-a-task-back.md) to free space.

- **A resync can clear the legacy task retirement fences for the same node run** (t-962). If a startup event fell out of retained
  history, a full resync can send NodeOnline for the process that is already running. The hub clears that run's fences. The events
  skipped by the resync are outside replay.

- **Scoped IPv6 listener URLs need an encoded zone delimiter** (t-966). A local listener such as `[fe80::1%2]:7443` keeps the
  raw `%` when it becomes the node's URL. Encode the delimiter as `%25` for the URL.
- **Listener moves after a takeover can require a node restart** (t-966). A node that has been running since before a hub takeover
  picks up a later change to the local listener on its own next start.

- **Copy last reply for Claude Code and Codex** (ADR-0150 build step 4, t-946, 2026-12-03): only WrongStack's manifest has `[reply]`.
  Claude Code's and Codex's assistant records need checking on a real version (keys only) before their `[reply]` is written; until then
  the window does not offer it for them and Shift+R in the terminal client answers "Agora cannot read the replies of this kind".
- **ADR-0147's notice does not reach a narrow Codex or WrongStack pane** (w2, 2026-12-03). The notice is 112 to 140 characters;
  `codex.toml` and `wrongstack.toml` read their `input_box` from one line only, so the node types it only when it fits on the box's
  line (review F2) and otherwise records `skipped reason=narrow` and tries again later; such an agent in a pane narrower than the notice
  is never told. `claude-code.toml` reads a box of several lines. To fix: a multi-line `input_box` for both kinds from captured wrapped
  screens (fixture screens first). ADR-0145's first message has the same limit for a long text (there it is typed and left unsent).
- **The window's count of messages waiting for an agent** (ADR-0147 point 5, 2026-12-03): not built, as the agent's state in the
  snapshot has no field for it; needs a schema step (the maintainer's OK). The node already counts them (`Mesh::unread`).
- **A removed browser trusted again by hand acts, while the window tells it it never can** (mac/agent-40, t-937 RM-36, 0.3.52,
  2026-12-03). The owner removes browser B in the window. Then, on a machine, the owner runs `agora node trust <B's id> <B's old key>`
  by hand. B, still signed in with that key, starts agents from the window and answers approvals on that machine, and it survives a
  node restart; the device-trust log reads "revoke … remembered" then "endorse … device.revoked". The hub's own re-approval stays
  refused; the node honouring the owner's explicit hand trust is by design. But B's window says "its key can never be approved again
  … what they ask is refused", which is then untrue. Options: `agora node trust` warns, and asks again, when the key is one the owner
  removed (the node remembers the revocation); and/or the hint says "unless you trust it again by hand on a machine". To decide with
  the trust work; low (it needs the owner at the machine).
- **A member's start window: Known folders name projects the member was not given, and Browse says "could not be listed"**
  (gmktec/agent-2, t-936 RM-26, 0.3.52, 2026-12-03). Repro: `agora hub user add rm --role member` and `agora hub user grant rm
  MACHINE/proj` on a machine whose node also knows other projects (two worktree projects from isolated starts, listed by `agora hub
  user projects`); sign in as rm, Start an agent. (1) Known folders lists `MACHINE · shell-…` for both worktree projects with their
  full paths, though only `proj` is granted (choosing one is refused: "Your role does not let you choose this folder."), so a member
  learns the names and paths of projects outside its scope. (2) Before the machine trusts the member's browser, Browse folders shows
  "The folder could not be listed." where choosing a folder shows the machine-trust notice; after `agora node trust --from-hub --yes
  --include-others --fingerprint …` it lists the project. To fix: the Known folders a member gets are confined to its grants (hub
  scope), and Browse gives the same trust notice.
- **The direct terminal path, once a hub is used across a WAN** (M3.8, ADR-0023, 2026-12-03): measure the hairpin (window and node on
  one machine, the hub across a WAN, `scripts/browser-harness.mjs`'s remote mode with `scripts/perf-relay.mjs` or `perf-panes.mjs`)
  when a second machine far enough away is free; the estimate `2 × RTT + ~1 ms` passes the 16 ms budget beyond about 7 ms of round
  trip, and the direct path is built if the measured echo does.
- **A Codex run with your login, for ADR-0118 decision 9** (**human**, 2026-12-03): a Codex run with your login to see hook events,
  review dialog and notify (ADR-0118 decision 9): a few tokens; yes or no. What was seen without a login is in
  [the note](../reviews/2026-12-03-codex-hooks-linux.md); the Codex hook format (M6.2) waits on this.
- **Desktop zoom shortcuts** (t-967, 2026-12-04, **decision**). Windows/Linux need a shortcut that leaves terminal keys alone;
  the page would have to tell the shell whether a terminal has focus, under [ADR-0048](../adr/0048-desktop-app-is-a-thin-tauri-shell.md)
  (the remote page currently has one command). The macOS `Cmd+Shift+=` alias is also deferred: the native menu API gives each item
  one accelerator. macOS has `Cmd+=`, `Cmd+-` and `Cmd+0`; Windows/Linux have the View menu items.
- **Desktop: preview in the system browser needs a ticket the browser can redeem without a command line** (t-832 desktop audit,
  2026-12-03, **decision**). The preview's "Open in a new tab" opens nothing in the desktop app: its entry address carries the
  one-time ticket, and handing it to the system's opener would put it on a command line (other local users read `/proc/*/cmdline`)
  and in the browser's history (ADR-0088: never logged, the opener's only). A design is needed first.
- **Run the desktop app's links on each system** (t-832 desktop audit, 2026-12-03, **mac**, **win**, release checklist). The
  navigation and new-window rules (`apps/desktop/src-tauri/src/nav.rs`) are tested as a decision only; the mock runtime cannot
  drive the webview or the opener. On macOS (WKWebView), Windows (WebView2) and Linux (WebKitGTK), in the built app: a conversation's
  https link and a terminal link open in the system browser, a second click opens it again, the window itself never leaves the hub's
  page, the plugin frame still loads, and the preview pane still shows a forward where the system can show one. Done on macOS
  (2026-12-04, [review](../reviews/2026-12-03-desktop-macos.md#links-the-plugin-frame-and-the-preview-2026-12-04-fifth-run)), with the
  page's own clicks behind a locked screen; left: Windows and Linux.
- **The desktop app shows no preview** (t-395, 2026-12-04, **mac**, to decide). The app reaches the hub through its own loopback
  tunnel, so the hub refuses every preview entry with `preview.unavailable` / `no_origin` (`docs/specs/preview.md`), and the pane tells
  the person to open Agora at its own address and port, which the app cannot do. Either the tunnel also carries the preview's ports
  (networking: a design change), or the pane says in the app that previews open in a browser.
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
- **`Files::watch` counts only files toward its bound** (t-812, 2026-12-03). Its walk stops at `MAX_ENTRIES` files, but folders do
  not count, so a workspace of many empty folders is walked whole on every poll. Dormant: nothing calls it today. Count every entry
  (as `disk_usage` does) before it is wired up.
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
- **Node-local and aggregate board limits** (gmktec/agent-2's G020 (b) recheck, 2026-12-03). The shared board has per-project
  active and archive limits (ADR-0148). The node-local broker still keeps every task. The terminal client keeps at most 4096
  tasks and leases that overflow the snapshot (`MAX_OVERFLOW_ITEMS`), so the aggregate view can silently miss tasks. Give
  node-local boards a retention limit or have the terminal client say that it shows only part of the board.
- **Owner task detail escapes CR and emoji joiners** (t-942). Consider normalising CRLF to LF and preserving valid emoji
  sequences when escaping untrusted task detail.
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
- **File lease path aliases beyond NFC and case folding** (t-581, t-702, t-780). Windows aliases such as trailing dots and 8.3
  names can still name the same file. On upgrade, the projection can briefly show no holder when one agent held two spellings
  that now compare equal and an old event releases one. A new grant restores the projected holder.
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

- **ADR-0118 step 4/5: Codex's hooks, and hooks on Windows.** Claude Code's shipped manifest has `[hooks]` since 2026-11-30
  (checked on 2.1.332 on macOS, [the note](../reviews/2026-11-30-claude-code-hooks-macos.md), with decision 9's amendment:
  `PermissionRequest` says blocked too). On Windows no hooks file is written, for any agent, confined or not, until a check of how the
  tool runs a hook command there (its quoting is POSIX today, `agora_platform::HOOK_COMMANDS_POSIX`); Linux and macOS give a confined
  agent its hooks file read only (decision 8). Codex waits on its own check: without a login (2026-12-03,
  [the note](../reviews/2026-12-03-codex-hooks-linux.md)) 0.172 blocks at its sign-in screen, runs no `-c` hook and no `notify`
  headless, and keeps hook trust by content (`hooks.state…trusted_hash`, the "Hooks need review" dialog).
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
- **Shared MCP servers for WrongStack** (ADR-0122 step 3b): its `--mcp-config` has not been checked for a second file. (Codex gets them
  as `-c` overrides through `[mcp] server_flag` since 2026-12-01; no secret is on its command line.)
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
- **WrongStack agents have no mesh** (external, WrongStack 1.7.22, 2026-11-27): `wstack --mcp-config <file>` starts Agora's
  `agora mesh stdio` and completes `initialize` and `tools/list`, but WrongStack never adds the server's tools to its catalog
  (`tool_search` finds none; `tool_use` says "not found" for every name). Reproduced with a one-tool stdio server; a project
  `.mcp.json` is not read and `wstack mcp add` refuses ids outside its own catalog. Nothing to change on Agora's side; a note went to
  WrongStack's developer. Recheck on the next WrongStack release (the `wrongstack` manifest's `[mcp]` stays as it is).

- `prompt.prepare` has been shown in a real browser only refusing: the demo window has no hub, so it cannot type to an agent. Placing
  the text, the plugin line, Send held until the person comes, the read-to-end hold and the extra question are covered in jsdom
  (`pluginDraft.test.tsx`). Add a real-browser run against a hub with a structured fake agent (agora-ac's review of 18e26b43).
- Plugin actions (ADR-0114 Amendment B, T82) rest on `navigator.userActivation` in the engine. Before the release that ships them, run
  `scripts/e2e-plugin-gesture.mjs` and `scripts/e2e-plugin-actions.mjs` once in the desktop app's own webviews (WKWebView on macOS,
  WebView2 on Windows, WebKitGTK on Linux), not only in Playwright's builds (agora-ac's review of 7b0292c4). Done: the gesture
  proof in WKWebView (2026-11-30) and in WebView2 (2026-12-01, 14 runs of 16: the first two after the app first started failed the
  "click elsewhere" check, not seen again; `docs/ux/plugins.md`), and in WebKitGTK (2026-12-01, under the hub's frame policy once it
  named the page's own origin). Left: the actions script in all three, and a WebView2 run with the operating system's own input.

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
  - The node forces short submodule diffs (t-767). Git still resolves the checked-out submodule's HEAD for work-tree comparisons.
    Constraining that lookup to the expected Git directory remains open.
  - What a refused folder loses: a folder whose `.git` names a Git folder outside it (a submodule, a separate git dir), a linked
    worktree `git_dirs` cannot verify (a moved worktree with a stale back-pointer), or a Git folder with links inside (an old `repo`
    layout) is no longer read by the node at all: no changes, no log or status, and it cannot be added as a project
    (`discover_checkout` says it is not a repository). Allowing a verified superproject path for submodules would bring that case back.
- t-947 4b (replication): the table feed sends `settings` whole on any change (265 KB on blackview), and busy keys (task pickup outcomes,
  dispatch provenance, owed board notices) can change every 5 s round: up to about 53 KB/s to each standby on a busy hub. Sending only
  the changed keys needs a later schema item (an additive field or a new message meaning "replace only these keys"; today a
  non-append `ReplicaTable` replaces the whole table), with a digest per key prefix.
- ADR-0142 Amendment B (t-948, 49f171137): the hub reads a kept release's files (`releases::read_bounded`) only as regular files of
  their own, checked without following a link before the open and again on the opened handle, but with a plain `open`: a link
  swapped in between the two is followed. That needs write access to the hub's private releases folder, so it is accepted for now
  (agent-113, 2026-12-04). Closing it means passing the platform's no-follow opener in, as `proxy::read_from` takes one.

## Windows (**win**)

- **The standby e2e tests run on Unix only** (t-947 4e, agent-113's review): `crates/agora/tests/hub_standby_replica.rs` and
  `crates/agora/tests/hub_takeover_standby.rs` are `#![cfg(unix)]`, because their fake `systemctl` first on `PATH` keeps the real login
  service out of reach. They need a fake for the Windows logon task before they can run on WHITE.
- **`/dev/shm` is shared between confined agents** (G014 review nit, agora-86): the Linux device list keeps `/dev/shm` writable, as every
  confined agent of the user needs it for POSIX shared memory, so one confined agent can read or replace another's shared-memory objects
  there. Not a regression (it was writable before G014 with all of `/dev`); a per-agent `/dev/shm` would come with the private devpts below.
- **A private terminal space per confined agent** (G014 option B, an ADR candidate): today a Linux agent that must make terminals of its own
  (`tmux`, `script`, `expect`) needs `sandbox.write = /dev/pts`, which opens every terminal of the user to every confined agent. A mount
  namespace with its own `devpts` instance (`newinstance`) per confined agent would let it make terminals without reaching anyone else's.
- **The rest of a pipe agent's session is ended by pid number** (M1.5 audit round 1, agora-platform unixhold.rs `kill_rest_of_session`, beside
  t-582's kill-tree note): it reads `getsid(pid)` and then `kill(pid, SIGKILL)`; a session member that ends between the two calls, with its
  pid reused at once, would be signalled. A microsecond window that needs the pid space to wrap; not reproducible without controlling pid
  allocation. A pidfd per process (`pidfd_open`, check its session, `pidfd_send_signal`) would close it.
- **ConPTY and Windows process review** (t-582, 2026-12-01, a static read; white/agent-73, see docs/reviews/2026-12-01-review-debt.md):
  (W1, a resize after the console was closed, W2, the process running before it was in its job, and W3, a bare program name looked up
  on the caller's PATH, W4, a kill that skipped the job once the root exited, and W6, a pipe's name left free after a failed
  connect, are fixed.) W5 (low, winproc.rs, `spawn_detached_with`): the empty input and the log are made inheritable for the one
  `CreateProcessW` call that lists them (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST` takes only inheritable handles), so a child that another
  thread starts through std in that same moment inherits them too: std serialises its own starts with a lock outside code cannot
  take. Both files are closed right after the call, so at most that child keeps them open. Not fixed (agent-113, 2026-12-01): closing
  it needs every start in the process to go through one lock of ours; worth revisiting only if Agora ever starts processes from many
  threads at once.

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
  confirmed the PowerShell 5.1 registry and Git Bash/MSYS startup limits. Authenticated agent behavior and external network remain
  unmeasured.
- **Holder link G2:** widen `holder_link_write_bound`'s window if it ever flakes (none seen).
- **Shutdown-safe state:** a real log-off / `shutdown /r` run of #1231's session-end window (on hold until the maintainer says go).
- **Store PowerShell leaves the terminal's job:** `pwsh` installed from the Store (WindowsApps, the default install) started in a terminal,
  and everything it starts, is outside that terminal's job object (WHITE 2026-11-27: `cmd` -> `pwsh` -> `claude`/`codex`, the job lists
  only `cmd`; Windows PowerShell 5.1 and `cmd` children are inside). So the job's limits (`make_job`: process memory, CPU time) do not
  reach them. A stop still ends them: closing the pseudoconsole ended `pwsh` + `claude` after 1.3 s and `pwsh` + the `codex` tree after
  23 ms.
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
  - **decision:** build that sweep (with the 1 s process snapshot `foreground_pid` already reads), or document the gap as a limit of the
    job on Windows.
- **Performance budgets missed on Windows 11** (ADR-0022, tracked, not relaxed): the node's first start after a boot, 2 760 ms against
  200 ms (warm it is 65–79 ms since 2026-11-30, `docs/design/performance.md`; the first start after a boot needs a reboot to measure
  again); keystroke → echo p95 18.21 / 17.45 ms against 16 ms (likely the ~15.6 ms timer tick in ConPTY, not measured alone).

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

- **An install folder that links into the node's own folders is still searched** (#1262 review, agent-86, 2026-12-03). The node drops
  an `install_dirs` folder whose real path leads to a secret home folder (`sandbox::install_dir_refused`), and the literal `~/.agora` is
  refused at load, but a link such as `~/.tool/bin` → `<AGORA_HOME>/data` passes: unlike `program_folder_opened`, the check does not
  get the node's protected paths (`protect`, `data_dir`, `control_token`). Linux's `refuse_reachable` still refuses that launch and
  macOS's deny list closes the paths, and manifests are the owner's, so it is low. Fix: give the check the node's protected paths, or
  make it from `SandboxPolicy`.

## Flaky tests (fix with a proof)

- `crates/agora/tests/hold_node_pipes.rs` `a_message_delivered_before_its_node_restarts_is_still_in_the_kept_agents_inbox` failed once
  in CI run 47295078724 (rust ubuntu, main 7020c48eb, 2026-12-04): after the node restarted, `inbox` answered `[]` ("the unread
  message is gone after the node restarted", `:564`). On blackview at the same commit it passed 10/10 alone and 6/6 in the whole file
  (29 tests in parallel). Suspect: the kept inbox is read back before the restarted node has loaded it, or ADR-0147's read mark
  racing the restart. Prove it with a loop under CPU load before changing the test or the node.
- `scripts/e2e-plugin-hub.mjs` failed once in CI run 47248835085 (web, main 72f248496, 2026-12-04): after the person allowed
  `agents.read` and closed the dialog, the plugin's frame never appeared ("the run went through: locator.getAttribute: Timeout 15000ms
  exceeded" at `:71`, 3/4 passed). The same script passed 12/12 on blackview right after. Wait for the frame itself before reading its
  attribute, and print the layout when it is missing.
- `crates/agora/tests/front_door.rs` with `--test-threads=4` on gmktec (Linux, 2026-12-04, at 07187e9d, also without K19's hook):
  `a_service_started_supervisor_finds_its_folder_and_writes_its_log` fails about one run in three at `:778` with an empty
  `logs/node.log` (the wait at `:766` passes once `agent list` answers, before "Node is running" is in the log). It passes alone
  (5 of 5) and the file passes with `--test-threads=1`. Likely the test reading the log before the supervisor's `--log` writer flushed it under load: wait for the line.
- `hub_takeover_partition::over_a_cut_with_the_old_hub_running_both_serve_until_the_link_heals` timed out once on Windows in
  [CI run 47157426251](https://github.com/ersinkoc/Agora/actions/runs/47157426251) at ca9393546 (v0.3.52, 2026-12-03): after
  `to_n.heal()` the proof-only notify did not reach the old hub within 60 s (`:51`). `1bcc5a15d` adds target and timing output on a
  timeout. Both partition tests later passed on Windows in 22.61 s in
  [run 47220870028, job 144662449848](https://github.com/ersinkoc/Agora/actions/runs/47220870028/job/144662449848).
  The earlier failure is intermittent; its cause remains unconfirmed. Board t-941 (WHITE).
- `apps/web` full `vitest run` on WHITE (Windows 11, white/agent-73, 2026-12-04, at 032a7851b): 23 to 26 tests fail by their 5 s
  limit (`TestTimeoutError: Test timed out in 5000ms`), a different count each run, in `src/appViewerGates.test.tsx`,
  `src/keys/palette.test.tsx`, `src/components/reviewFixes.test.tsx`, `src/net/skipApproval.test.ts`,
  `src/themes/ImportDialog.test.tsx`, `src/themes/ThemeEditor.test.tsx` and a property test in
  `src/themes/import/convert.test.ts`. The same 7 files run alone pass (97 tests). Load on this machine with every file in
  parallel, suspected; not seen on the other machines yet. Fix with a proof: a per-file limit or fewer workers on Windows, measured.
- `scripts/e2e-plugin-hub.mjs` (CI web job, ubuntu, run 47065192311 at 9a555a3a3, 2026-12-03): after "Look at it", allowing
  `agents.read` and saving, `iframe[data-plugin-frame="sample-agents"]` was not on the page within 15 s (`locator.getAttribute:
  Timeout 15000ms exceeded`, the fourth check). Green in run 47061520027 an hour earlier on 074435dce and in blackview's local CI;
  nothing between them touches plugins. Read the run's log at the next red one: whether the grant reached the hub (the row said "It
  sees one thing you allowed" first) and whether the pane was placed but the frame not yet mounted.
- `crates/agora/tests/helper_signin.rs` `a_sign_in_on_the_agents_terminal_reaches_nothing_agora_keeps` (blackview, 2026-12-02,
  t-805): the first combined Cargo run stopped at `Running tests/helper_signin.rs` / `running 1 test`, with shell exit status
  `143` and no assertion or test result. The isolated retry passed in 21.94 s and the next CLI suite reached a pass for this test
  in 17.01 s. The source of the interruption is unknown.


- `scripts/e2e-plugin-gesture.mjs --engine webkit` on macOS (Playwright WebKit, mac/agent-40, 2026-12-01, on the frame-origin
  policy of 8083277c): 1 of 3 runs had timing misses, which the script before 8083277c shows too; the sandbox checks passed 45/45.
- `scripts/e2e-plugin-gesture.mjs` in Chrome on macOS (Chrome 158.0.8127.89, macOS 27.2.1, main c60bd079, mac/agent-40, t-649,
  2026-12-02): `FAIL a click elsewhere gives the window activation while the frame is inert and unfocused (so the window checks both)`
  in 2 of 2 runs (the full sweep, then once alone); its other checks passed. The same script with `--engine webkit` passed 1 of 1 there.
  Not looked into yet; WebView2 showed the same check failing in its first two runs after the app started (ADR-0114 entry above).

- `crates/agora-node/tests/agent_spawn.rs:639` `a_decision_as_the_request_is_made_finds_it_and_frees_the_caller`: "the start did not
  reach the approval queue: Timeout" (its 30 s wait on `pause_next_filing`) once on Ubuntu CI (run on 0fbbe5ab, a test-only change in
  the agora crate). Not the decision's slot release (the test reads the reply only after the decision returned; a 3 s pause after
  the outcome in `Spawner::decided` still passes). The test now says which start, whether the parent still runs and what the call
  answered; read that on the next red run.

- `agora-node` `doctor::tests::a_version_probe_that_does_not_end_is_killed_and_counts_as_not_working`: the script that answers at once
  read `None` again on Ubuntu CI (run on 1b4e614d), now with the 10 s limit 634a3d8e gave it, so that commit's diagnosis (a slow `sh`
  start against 500 ms) was wrong. What is left: `version_of` gives `None` when the spawn fails (only `ETXTBSY` is retried, for 1 s:
  another test's fork can hold the just-written script open until it execs) or the script does not exit 0. The test now says which
  step missed (`Missed`: the spawn's error kind, output still open, no exit, or the exit status); read that on the next red run.
  No repro on gmktec-ubuntu (2026-11-30): `doctor::` 160 times, 16 at a time beside 12 busy loops, and 24 times alongside the forking
  `git::`, `supervisor::` and `daemon::` tests at 16 threads, all green.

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
  on CI run 46261157676 (88840a0c, a node-only commit): `stopped: ""; frames left 1`. Not looked into yet. Again on run 46306576945
  (97e05651, a test-only commit), the same words.
  Also in Chromium, on gmktec-ubuntu only, with `scripts/e2e-plugin-sandbox.mjs` (2026-12-01, 2 of 2: on the unchanged tree before
  8083277c and on 02fbc08a): `stopped: ""; frames left 1; keys in the frame before the key ""`, the other 44 checks green; blackview
  passes 45/45 on the same tree.

- `crates/agora/tests/front_door.rs:330` `status_says_not_connected_while_the_hub_refuses_the_node` failed once on Windows CI (run on
  d9f36145, a doc-comment-only commit): "The node could not leave the job of the terminal that started it … did not start within 20 s".
  Again on Windows CI (run on d9f36145, a docs-only commit): "The node did not start within 20 s", after its note that it could not leave the terminal's job.
  The first failed 15 s after the suite began, before the 20 s wait could run out, and no "could not start" line followed: the spawn
  worked and the lock's process (the supervisor) was seen ended. Candidates: the supervisor missing the 5 s `HANDOFF` for the front
  door's lock write, a refusal by the node child, or a binding failure under CI's job; each leaves a line in `node.log`. The front
  door tests now print `logs/` when a start fails: read it on the next sighting before changing anything. Passes 11/11 on WHITE.

- **Fake-agent sleeps that tests may time against stretch on macOS** (macOS-suspect, unproven, 2026-12-04). macOS stretches a background
  process's short sleep: a 120 ms `thread::sleep` took 120–270 ms on the Mac at idle (p95 270), which was the `skip_approval` flake (fixed
  with a clock wait). The same may hit these, where a test waits for what comes after them; fix only one a test is proven to miss:
  - `crates/agora-fake-agent/src/adapter.rs`: `--report-delay-ms` (the report after a prompt), `first:` (the answer 300 ms after the
    words), the 25 ms pacing of the flood prompts, `slow-bypass`/`split-bypass`'s 400 ms of work;
  - `crates/agora-fake-agent/src/acp.rs`: `login-wait-ms`, `AGORA_FAKE_ACP_INIT_DELAY_MS` (initialization), the 200 ms steps of the
    tool call and plan updates.
  The long ones (1.5 s and more: `later-flood`, `later-ask`, `hold`, `ask-late`, `ask-deaf`, `hang`) were not measured; a stretch of the
  size seen (~150 ms) is small beside them.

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

- `crates/agora/tests/hub_link.rs` `a_resync_keeps_a_running_agents_shared_board_work` failed once on Ubuntu CI (c88b1564: a `lease_acquire` for `alpha/agent-1` answered `agent.not_found` right after the links came up), passes locally 3/3; and `crates/agora-node/tests/agent_spawn.rs` `a_decision_handled_as_the_node_stops_starts_no_helper` failed once on Ubuntu CI (b6305592). Both look like a race between a link coming up and the hub knowing the node's agents; reproduce under load before changing either. The same answer came again in the shared scene of `board_calls_during_a_resync_never_free_a_running_agents_work` (tests/hub_link.rs:532, `lease_acquire` for `alpha/agent-2`, CI run 46215902890 on 9a7d2a33, a TUI-only commit; again, the same line, in CI run 46251759674 on df96be61, a test-only commit), 0 of Again in a full `agora` run on blackview (2026-11-30, round 9 of the shared checkout's audit), 5 of 5 alone. Again `a_resync_keeps_a_running_agents_shared_board_work` in a full `agora` run on blackview (2026-12-01, t-601 N3b-1), 3 of 3 alone and the next full run green.
40 alone on blackview; the node records `AgentStarted` before it answers the start, so look at the resync snapshot under the 16 KiB event cap next.
No repro on gmktec-ubuntu either (2026-11-30): the resync tests 36 times, 6 at a time, and the whole file 24 times, 6 at a time beside
16 busy loops, all green.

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

- `preview::a_connection_carries_bytes_both_ways_unchanged_and_reaches_only_its_port` (tests/preview.rs:570, `accepted == probed + 1`):
  failed once in CI on ubuntu-latest at a7cb134f (reported by the Windows session, 2026-11-27); later runs on main passed. The count of
  connections the echo server accepted likely races the node's port probe (a probe that lands after `probed` was read). The same run's
  `web` job failed at "Install Chromium" (infrastructure).

- `preview::one_connection_over_the_cap_is_answered_then_ended_with_budget` (tests/preview.rs:684): the program observed 33
  connections against a cap of 32 once on Linux on 2026-11-27. The isolated retry and a second node integration run passed.
  2026-11-30: neither preview count test failed in 48 runs of the file, 6 at a time. Not the hub re-probe after `REPROBE` (5 s): the
  test node has no hub CA source, so `is_a_hub` never connects. Unproven candidate for both: the echo listens on an ephemeral port
  that another test in the process freed, and that test's forward still dials it (one stray accept). If it is seen again, give the echo
  a port outside the ephemeral range (as `panelcmd`'s `quiet_port`). 2026-11-30 on gmktec-ubuntu: 40 runs of the file, 8 at a time,
  no failure. The only dial of a freed port in the file is the `not_loopback` open of `silent` (preview.rs:331), and Linux gave a
  just-freed port to the next `bind(0)` once in 20000 tries there, so a stray dial is unlikely. Another candidate fits both counts:
  `settled` gives 0 when the probe's accept comes after its 5 s, and that late accept then counts as one more relayed connection.
  2026-12-03 (t-832 F2290): the stray dial is closed: the `not_loopback` open now uses a quiet port (20000–30000, outside every
  ephemeral range), which no other test's echo can be given; if either count fails again, only the late-accept candidate is left.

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
