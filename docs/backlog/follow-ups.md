# Follow-ups (from 2026-11-26)

Small leftovers, suspected bugs and flakes that used to be GitHub issues. From 2026-11-26 the repository keeps no open issues or pull
requests: work lands on `main`, and what is left is listed here or in the [roadmap](roadmap.md). An item is removed in the commit that
fixes it; one that needs a decision says **decision**, one that needs another machine says **win** or **mac**.

Sources: #1150 (the low-priority list from the 2026-11-23 reviews onward), #1125 and #895, all closed with a link here.

## Bugs and design gaps

- **Which id Claude Code's hooks report after it moves a running conversation in place is not measured** (t-12337, agent-249).
  The node keeps the held (launch) id for the live run, so if the hooks name the new file's id instead, decision 6 refuses them.
  A person would see the agent's card stuck on a stale state (hook states stop, only the screen speaks) and its stand mail stop,
  until its next resume (which runs under a new id and heals it). On blackview no Claude agent's hook states have reached the hub
  since 12-17/18 (agent-279's count, m-…875); whether that is this or another cause is open. Measure at the next login-change fork:
  the session ledger's `session_mismatch` flag for that run says the hooks named another id.
- **The Chat view and the last reply read the launch id's file after Claude Code moves a conversation in place** (t-12337). The
  resume follows the moved file and the usage reader counts it (t-12333), but the transcript and `AgentLastReply` readers still open
  the held id's file, which ends at the fork: an agent's chat shows nothing since the move until its next resume, and a "Continue
  one" of that id from another agent shows only the turns before the fork.
- **A moved conversation Claude Code refuses to resume is retried until the restart limit** (t-12337, agent-249's S3). The node never
  falls back to the launch id, as that would silently lose the turns since the move; a person sees a resume failing as for any
  refused id. If it happens, a fallback that asks the person first would be the place to change it.
- **The agent card's back side lacks three actions the design listed** (t-11470, deferred by the maintainer, "not now"): Move to
  another project, the agent's own preview, and setting its colour. The back side has the rest; these wait for his go.
- **A real Claude Code question can still read as not waiting from the screen when quoted text sits in its last rows** (t-12312,
  agent-249's read). The six blocked rules give way to "· esc to interrupt" or a whole prompt box (a rule, the `❯` row, a rule) in
  the bottom 12 non-empty rows, and a real question draws neither, but a dialog short enough to leave quoted text of either above it
  in those rows (the shortest captured one, `menu.screen`, has 6) reads as not blocked from the screen. The hooks' `PermissionRequest`
  still says blocked for a permission question or AskUserQuestion. The same quoted words also keep the `[[ready]]` rules (which
  exclude "Esc to cancel" and "Enter to confirm") from typing into an idle agent until its screen changes. Unverified on 2.1.353:
  the exclusions rest on the 2.1.319–2.1.351 captures.
- **The Classic row shows no acts-without-asking sign for a session switched into a mode that skips approvals** (t-12193, agent-249's
  review). Card designs show it (`CardNoAsk`, which follows `actsFreely(session)`); the plain row's `NoAskBadge` follows only how the agent
  was started, so a T15 sign is missing there. **decision**: whether Classic follows `CardNoAsk`. The hover tools' copy follows whichever
  the row draws.
- **A hovered Agents-list row's tools chip leaves a 2 px sliver of the row's state mark above it** (t-12193, agent-272's N1). The chip is
  `h-fit my-auto` and the state mark sits higher than its 24 px box, so a sliver shows over the chevron in every theme. Already on main
  before t-12193.
- **ADR-0168's context says a terminal agent's approvals already show as request cards** (`docs/adr/0168-…:30`); they do not: Needs you
  shows such an agent only as a row that opens it (`HomeQueue.tsx:98-101`, found by t-12267). Correct the line (an Accepted ADR: a
  one-line note pointing at ADR-0200) when ADR-0200's layer 1 lands.
- **A measure loop in the tab strip still blanks the whole window** (t-12201, agent-249's review). TabStrip measures itself after every
  render, and a "more" button that comes and goes has twice ended in React's #185 and a blank page (t-2276; t-12201, fixed in
  `24563df8b`). Defence in depth: stop flipping `edges.overflowing` after a few changes in one task and keep the last answer, so the next
  unknown oscillation leaves a slightly wrong strip instead of a dead page. A third case: `e2e-language-choice`'s one-off #185 (t-12196)
  was the same loop; under a 4x CPU throttle it is red 3/3 without `24563df8b`'s change and green with it.
- **WebKit's keyboard traversal in `e2e-card-more`** (mac, 0.3.90, `c5320007f`). Chromium passes the standard CI test.
  Playwright WebKit 2388 on macOS 27.2.1 skips the card's Rename, Actions and More buttons with plain Tab. A scratch run using
  Option+Tab reaches More in four presses and passes the rest of the test, including focus after Escape and axe. If the suite is
  added to the WebKit CI lane, use the engine's keyboard traversal that reaches clickable controls.
  [Safari keyboard shortcuts](https://support.apple.com/guide/safari/keyboard-shortcuts-and-gestures-cpsh003/mac)

- **The desktop app's icons still show the old letter mark** (t-12053 N1b, 2026-12-21). The window, `apps/web/public/icon.svg` and its
  PNGs draw the wing-A (`kit/BrandMark.tsx`'s `MARK_PATHS` on Dark's brand pair); `apps/desktop/src-tauri/icons/` (PNG, `.ico`, and the
  macOS and Windows sizes) are redrawn from the same paths with slice N8, which owns the desktop app and checks them on each OS.
- **`AgentSnapshot.model`'s comment in `schema/agora/v1/client.proto` still lists ADR-0123's old order** (t-12073, 2026-12-20). The
  model reported since the start now comes before the launch setting `model` (ADR-0123 Amendment A). The field's shape and meaning
  are unchanged, so only the comment is stale. It waits for the next schema edit with the maintainer's OK. Also left from t-12073:
  one recent WrongStack session file on blackview names two models in its `llm_response` lines. Whether that is a switch or a helper
  writing into the same file was not checked (content was not read). If it is a helper, the chip would show its model while it works.
- **The window names a launch `model` only for an agent this browser started** (t-12073, 2026-12-21). Its session bar's "Started
  with" reads the browser's own launch memory (`launchMemory.ts` `startedWith`), so an agent started from another browser, the
  terminal client or another agent shows only the model it runs on, even though `AgentSnapshot.launch_settings` (the window's
  `launchSettings`) carries what it was started with. The terminal client already lists it (ADR-0123 Amendment A, point 3). Reading
  `launchSettings` there is a small window change with a design read.
- **Home's Working cards have no progress line yet** (t-12121, ADR-0024 Amendment D decision 7.4, 2026-12-21). The mockup shows "steps
  done of all" where the agent reports a plan, but a plan's steps reach the window only through an open chat's own stream
  (`chat.subscribe`, chat agents only), and ADR-0161's activity line carries the step's words, not a count. Drawing it needs the count
  beside the activity line (a schema change, with the maintainer's OK) or a per-agent plan summary the hub keeps; never a guess.

- **A detached WrongStack helper used by just one agent can keep running after stop** (t-11976, Linux). After
  `agora agent stop`, a populated `agora-agent-…` scope can remain indefinitely for `wrongstack` or `wrongstack-acp`.
  Both skip the final scope cleanup to preserve helpers serving other clients. Give shared helpers independent ownership
  outside the agent's scope. Before restoring cleanup, verify on Linux, Windows and macOS that stopping A leaves B served,
  new clients reuse the helper, the last client's exit ends it and A's exclusive processes are cleaned up.

- **On a narrow phone the top bar's activity is still cut short** (agent-272's read of t-11904, measured in t-12056, 2026-12-21): at
  320 px a working agent's subtitle reads "● Working · Running a…" (76 px, a clean ellipsis, nothing overlaps); from 341 px to about
  375 px the machine comes back and both are cut ("● Working lap… · Runni…" at 360 px). Showing it whole needs a move: the machine rule
  widened to about 375 px, the state pill as a dot only while an activity shows, or a two-line subtitle that makes the bar taller. The
  leader puts these to the maintainer; none is built.
- **Esc closes a chip's tooltip and the dialog under it at once** (t-12188, agent-249's S2, 2026-12-21): the kit tooltip
  (`components/Tip.tsx`) closes on Esc from a capture listener but lets the key through, so with a chip focused inside a dialog or the
  phone's sheet one Esc closes both (true of the acts-without-asking sign alone before, now of every chip). Esc should dismiss the tooltip
  first and the dialog on the next press; scripts that press Esc once to close an overlay (e2e-reachable's closeOverlays) then need a
  second. Also (S3): a chip held open by keyboard focus and another under the resting pointer show two tooltips, as each chip owns its
  state; one open tooltip at a time (agent-272: B's hover hides A's, and A's comes back on B's leave while A keeps focus) would need a
  shared owner. Left alone in the 0.3.91 freeze.
- **On Windows a program that sets only focus reporting loses it after an unclean take-up** (t-12031, agent-249's read; Linux and
  macOS fixed by t-12310). A Windows pseudo console turns 1004 on for every program at its start, so there 1004 alone still counts as
  quiet (counted, no Windows terminal would be quiet and a take-up could write over the file it needs). Telling a program's own 1004
  from the pseudo console's needs to know what ConPTY does with a program's `?1004h`: passes it on, or keeps it itself (agent-134 is
  capturing it on WHITE). If ConPTY keeps it, there is nothing to tell apart and the row goes. Harmless (a missed focus event).
- **The macOS run of t-12344's socket numbers is owed** (2026-12-21, pushed with agent-249's OK, fix forward). On a Mac:
  `cargo test -p agora-platform --lib listeners -- --nocapture` (its line "macOS: socket … then …" says whether the kernel gave the
  reopened socket another `soi_so`), `cargo test -p agora-platform --lib listening_ports_tests` (each listening socket nonzero and its
  own) and `cargo test -p agora-node --lib preview_notice`. A red there means `sockinfo::SO` (macos.rs) is at the wrong offset; the
  product then reads every socket as unknown (0), which is the behaviour before t-12344, never a false card. Asked of agent-24 and
  agent-30.
- **Which real ACP agents take a prompt of images alone** (ADR-0199 Amendment B, "Measurement the build owes"; agent-272, 2026-12-20).
  The node sends the image blocks with no text block, proved with `agora-fake-agent` only. A person's run per chat kind (claude-code,
  codex, gemini, opencode, ...) records whether each answers it or refuses it (`adapter.turn_failed`); the record goes into the ADR.
- **A chat message of images with no words cannot be sent** (ADR-0199 Amendment A, 2026-12-20). The bubble now shows a message's images
  (`docs/ux/image-paste.md` section 5a), but Send still waits for words: an entry with images and no text would be an empty bubble in a
  window older than the amendment. Sending one needs a capability the window checks first, so older windows never get such an entry.
  Designed as [ADR-0199 Amendment B](../adr/0199-pasting-images-to-agents-chat-prompts-and-terminal-panes.md#amendment-b-a-chat-message-of-images-with-no-words-accepted-2026-12-20)
  (Accepted 2026-12-20, "1 evet"): a node capability and a changed promise on two fields, no new field. An out-of-date client still shows
  such a message as an empty one, since nothing between can hold it back. agent-272 builds it (protocol, node, window and TUI); the row
  goes with the last step.
- **Should the hub limit command bytes per window over time?** (decision, ADR-0199, t-11788, 2026-12-20). A frame carries up to
  1 MiB. The hub limits outstanding commands to 256 per window and queued commands to 1,024 per node. These counts do not bound
  the byte rate of uploads. The node checks each image chunk against 512 KiB after relay. Decide on a byte budget that keeps
  typing responsive during large uploads.
- **When can a chat agent release an image sent inline?** (decision, ADR-0199, t-11700, 2026-12-20). A consumed image still
  counts toward the agent's 32 MiB and 64 files until the agent ends. Decide whether to reclaim space after the adapter confirms
  delivery of the image bytes. A queued prompt still needs its file. Keep completed chunk retries idempotent and retain files
  sent by path for the life of the agent.
- **A window opened after a browser started learns of it only on the node's next renewal** (ADR-0196 D2, t-11594). The hub keeps no
  view of browsers, so the node says each running browser again every 5 minutes, a stored event each time. A field on the agent's
  snapshot (hub view) would show it at once and drop the renewals; it is a schema change and needs the maintainer's OK.
- **A browser's explicit DevTools port is said without a check that it listens there** (ADR-0196 D2, t-12128 review, 2026-12-21).
  `--remote-debugging-port=<N>` with N a port is reported as given; only `=0` is checked against the browser's own listener. That is
  the decision for now, since the port is a hint and View reads `/json/version` and shows nothing on any other answer. A listener check
  for explicit ports too would keep a wrong port (or a forged flag in a joined command line) out of the window altogether.
- **WrongStack's desktop session hosts outlive their agents** (t-11462's second finding, agent-62 from blackview's lines, 2026-12-19).
  On blackview six `wrongstack-desktop-native --session-host` processes ran, one per past session, after their agents were stopped or
  forgotten. agent-289 (WrongStack) left the mesh on `agora agent stop` at 13:41 and joined again 21 s later with no Agora wake or
  resume in `mesh-notices.log` or `node.log`, so its own session host (or a person) most likely brought it back. A note for
  WrongStack's team: end the session host with its session. Agora's side is checked (t-11866): a stopped agent's endpoint is gone (no
  socket file, no broker entry, a connection to the old path refused) and only the node's own start or resume opens one; while an
  agent runs, ADR-0158 serves only its own processes there; a connection held across the stop is ended with the endpoint. A join after
  a stop therefore needs the node to open an endpoint again (a start or resume, whatever asked for it), never a connection to the old
  one. One such resume is by design: a dormant agent (`go_dormant`, ADR-0167 Amendment B) is resumed for mail when `mesh.wake_resume`
  is on, so that is the first thing to rule out when a stopped agent comes back (here no wake or resume was logged).
- **The real-turn check of an image path is owed for Claude Code, Codex and WrongStack** (ADR-0199, t-11671, 2026-12-20; WrongStack
  t-12335, 2026-12-21): their manifests say `[paste] image = "path"` from the tools' documented behaviour (and `codex --image` at
  launch), and for WrongStack 1.8.18 from a reading of its source (white/agent-167), but nobody has pasted an image into a running
  Claude Code, Codex or WrongStack pane and seen the model describe it. One person with a login, once per kind: paste an image into the
  pane, send, ask what is in it; if the tool ignores the path, set the kind's `[paste]` back to `none`. For WrongStack also on macOS,
  where the node's data folder may lie under a linked folder (`/var` → `/private/var`): WrongStack refuses a path that is a link
  itself (lstat), which a linked parent folder should not trip. The window types the path as plain text, so a kind that ignores it
  fails in plain sight.
- **A stand before the first report after a forked take-up is refused** (t-10311, agent-249, 2026-12-18). A run taken up under the id
  its launch wrote down (ADR-0118 Amendment D's t-10311 note) moves the held id at its first report; a Stop-hook stand that names
  that id before any report is still refused (`session`). One refused stand, since state reports come with every turn. If a capture
  ever shows a run whose first contact after a take-up is a stand and that then never reports, add the same `forked` case to
  `stand_facts`, bound to the same launch and with the same token check.
- **Linux `worktree-offline` still reaches unix sockets and takes inbound TCP** (t-10728, t-12328). TCP connections are refused
  by Landlock, and every other IP socket plus io_uring by the seccomp filter of ADR-0047 Amendment B. Still open:
  - Pathname unix sockets stay as reachable as under `worktree`, so a docker socket, the user's D-Bus, an SSH agent or a local name
    service (systemd-resolved's varlink, avahi: a lookup through one carries a name out) can reopen the network. No kernel right
    exists for them (measured up to Landlock ABI 8).
  - So do abstract unix sockets below ABI 6.
  - A TCP socket that calls `listen` without `bind` is bound to a free port without Landlock's check, and a process outside connects
    to it (measured on Linux 7.0).
  A full block would be an empty network namespace in
  namespace mode (ADR-0151), with a unix socket kept for a local model. Not built: no decision yet. The window's label
  "Confined to its folder, no network" (`agent-confined-offline`) claims more than Linux does (agent-249's review S1): the machine's
  offline mode (`OfflineConfinement`) is not in its snapshot, so the label cannot say which machine it is; carrying it needs a schema
  field (asked of the leader with t-10724's NodeSnapshot fields).
- **Code cuts for the Linux binary (ADR-0022 Amendment C, option D)** (t-10866, t-10993, 2026-12-19). The maintainer took option B:
  the Linux limit is 42,000,000 bytes. The published 0.3.87 executable (41,380,600) is 619,400 under it; main at 474c794e4 is about
  41,544,000 (about 456,000 under, some 1.5 releases of the recent growth). t-10993 measured the cuts on that tree (`release-lto`
  unstripped, then `strip`; each figure is the stripped file's change, and the figures do not add up):
  - `Manifest`'s derived TOML reader: with no reader at all the binary is 721,280 smaller; of the removed code 547,399 bytes are the
    reader (`visit_map` alone 226,132), 49,240 toml code only it uses, and 62,725 `validate` and other manifest code a replacement still
    needs. So at most about 650,000, less what a hand-written reader over toml's `Table` costs (not measured). Each type is read once:
    nothing is duplicated.
  - `prost`: 3,043,184 bytes, of which 1,601,828 are copies under one name at different addresses, but most are not byte-identical.
    Sharing generics across crates (`-Zshare-generics`, nightly only, measured not proposed) saves 651,776 for the whole program; no
    stable code lever for `prost` alone was measured (non-generic per-message wrappers would be a large refactor).
  - The largest closure of `Node::start_inner` (`{closure#76}`, the `agora-supervise` loop, 131,129 bytes) is needed code inlined once:
    moving it out moves the bytes. Estimated, not built.
  - The stable sort in `LocalBoards::handover_rows` (22,898 bytes; preserve the order of tied rows) is not measured.

- **The linker's identical-code folding for the Linux binary** (t-10993, 2026-12-19; a build setting, so a decision of its own, not
  option D). `-C link-arg=-Wl,--icf=all` with rust-lld (stable) makes the 474c794e4 `release-lto` binary 738,560 smaller (`.text`
  567,632, unwind tables 170,840): it folds 550 KB of identical code, 203 KB of it `prost`. `--icf=safe` folds nothing (byte-identical:
  rustc gives the linker no address-significance tables). Two risks are unmeasured: performance, and code (ours, a dependency's or
  linked C) that relies on two functions having different addresses. Linux only (LLD). An unverified lead beside it: rustc is believed to
  share generics by default at `opt-level` `s`/`z` (not checked here), so a package-level `s` on the protocol-heavy crates may be a stable form of the shared
  generics above; it needs a build before anyone claims it.

- **The window's start path: two splits priced, neither taken** (t-10969, 2026-12-19; the leader: record, not now). The cached first load
  at CPU ×4 is 243 to 248 ms against 500 ([numbers](../design/performance.md#which-load-is-the-cached-first-load-t-10969-2026-12-19)),
  and the first reload after a release, on which V8 writes its code cache (~40 ms per MB of start-path script at ×4: index 26 ms,
  `windowMain` 44, `teamActions` 50), is about 400 to 430 ms. Two splits would make both smaller:
  - **P1, the protocol after the first paint.** `teamActions` (1,116 KiB) is 1,055 KiB of generated protocol (`src/gen/agora.js`,
    already without verify or convert, `encode` pruned to what is sent). Loading it behind the shell's first paint, through one loader
    for the 11 files that import it, would save about 50 ms of the first reload and 20 to 30 ms of every cached load (its own set-up is
    17 to 20 ms). The connection then starts after the paint, so live data comes no sooner. About 2 to 3 days; estimated, not measured.
  - **P2, the screens a start never draws, behind `React.lazy`.** About 300 KiB of `windowMain` (1,077 KiB): Phone 31 KiB, CardThemes
    29, FleetConsole 19, ThemeEditor 18, NetworkView 18, SharedSettings 16, FileManager 16, FleetMap 14, PluginsDialog 13,
    CatalogGallery 13, PackDialogs 12, the settings pages and the install and update dialogs. Estimated at about 12 ms of the first
    reload and 5 to 10 ms of a cached load; about a day, with a visual check of each one's loading moment. Polish, one screen at a time.

- **Linux root updater: a stopped run's claimed submission waits for an administrator** (t-8317 review, ADR-0151 Amendment B,
  2026-12-18). A run that systemd stops after renaming `ready` to `processing` leaves the claim, and every later `agora update` is
  refused as busy until an administrator starts `agora-root-step.service` or the machine restarts (doctor says so). Letting the
  account withdraw a claimed submission once the applying phase has expired would need an Amendment B change and a root-side read
  of the pending record; decide before building it.
- **xterm measures a character's width alone, per terminal** (t-10970, 2026-12-19). `apps/web/src/terminal/widthCache.ts` fills each
  terminal's width cache in one layout for 254 common characters and variants through xterm 6.0.0's private fields (`widthCache.test.ts` pins them).
  Any other character is still measured alone the first time each terminal draws it, which forces the page's style (5 to 10 ms while
  other panes redraw). Upstream, a batch measure or one cache shared by a page's terminals (xterm's own FIXME in `WidthCache.ts`) would
  cover every character and let `widthCache.ts` go; propose it to xterm.js, and drop ours when an xterm release has it.
  Since t-12075 the terminals of a page that share a font take the widths the first one measured (a page-wide map keyed by the
  font, sizes, weights, spacing and pixel ratio; nothing kept or copied while the fonts load). Since t-12085 the map is one per
  document, and a character outside the 254 is measured alone once a document (by the first terminal of its font that draws it): the
  others of that font take its width, and a refill measures it with the 254 in one layout. That first lone measure stays; upstream's batch
  measure would remove it.
- **Web bundle: two more cuts, both decided against for now** (t-7222, 2026-12-15, **decision**).
  The first cut (85b22fce6, `apps/web/pruneEncode.ts`) freed 17.8 kB of the embedded dist. Measured on 157c11783, the rest of the 40 kB
  goal needs two changes the maintainer rejected for now: (a) take the Gallery and Catalog pages (`#/gallery`, `#/catalog`;
  `screens.tsx` Gallery, `gallery/CatalogGallery.tsx`) out of release builds, 14.3 kB embedded and window gzip; the Docker visual
  regression builds from them, so a release-only exclusion needs a second build mode in `scripts/screenshots-*`; (b) replace
  `Event.encode` in `net/view.ts` `holdEarly` (the early-held byte bound that mirrors the hub's) with the frame's real length, about 9 kB,
  but it changes that bound. Lazy-loading frees nothing: `check-web-size` counts every file of dist. Also measured and not worth it:
  dropping `create` (287 B), re-encoding `oak.webp` (13 kB, visible grain), unused CSS (about 3 kB), unused locale keys (about
  3.5 kB a language; most keys are built from a prefix). The limit can be raised when a feature needs it.
- **Project specialists in running flows and board handover** (t-7148, ADR-0185, 2026-12-14).
  The owner can assign a specialty to a run and reuse its brief at launch. The wire fields are defined.
  `flow.specialists.v1` is advertised since ADR-0185 step 14 (t-9230), after the owner UI, both writers, restarts, relay, the pin and
  live-run checks and the stale-pin pause were built. Left: the real-machine checks of
  `docs/reviews/2026-12-16-specialist-acceptance.md` (real agents on two machines), and lossless board handover before permitting
  joins with definitions. ProjectTeam carries only base roles.
- **Additional conversation sources** (t-7148, ADR-0186, 2026-12-14). Add documented adapter event sources
  and readers with fixtures for ordering, run identity, rotation and redaction. Other terminal agents currently
  show their retained scrollback in Conversation.

- **Returning work reopens its flow-created review card** (t-6675, 2026-12-13, **decision**). The person's Return also returns the
  pending linked review report. Its card becomes Open and unclaimed and keeps the original title and link. Another agent can take
  that stale review card. Decide whether to finish it as Done by the person or archive it, and keep the person's decision in its history.
- **A late flow review report can still require a second decision** (t-6675, 2026-12-13, **decision**). If the person accepts the work
  before the reviewer reports, the review card's later report enters Review as Pending. Decide whether its `task_complete` should
  settle the report using the person's recorded decision on that exact work report. Keep the person's identity on the decision and
  preserve the separate decision for an agent-created review card.

- **A confined agent still ends at a node's restart or update on Windows, and a confined adapter on macOS** (t-6439 F2662,
  2026-12-12). The proof is in [the review](../reviews/2026-12-12-evidence-audit-restart-from-window.md), and the window says which
  agents stop (agent-216). On Linux every confined agent, and on macOS a confined terminal agent, now keeps running by default
  (`sandbox.hold`, [ADR-0160 Amendment A](../adr/0160-a-confined-agent-starts-without-forking-the-node.md), the default-on commit;
  `sandbox.hold = off` goes back). A Linux node offers `node.holder.confined.v1`, and the window's dialogs count its confined agents
  as kept.
  - **macOS:** real run (t-10675, 2026-12-18, a debug build of 61ce34dd7 on macOS 27.2.1, a supervised scratch node, `kill -TERM` as the
    restart): a confined terminal agent and its keeper kept their pids, the agent stayed sandboxed with no node, the next node took it
    up (`confined_by: seatbelt` in its record), and stopping it removed its Git file. A confined adapter stays the node's own start and
    ends with it. A macOS node does not offer `node.holder.confined.v1` yet (the leader's decision, t-6584 step 8), so the window counts
    every confined agent as stopping, the terminal ones too: it over-warns, it never under-warns. The decision is an honest count, not
    a holder path for adapters (a macOS `StartConfined` in pipes mode would be about 350-450 production lines and as many of tests):
    a second word for a macOS node whose keeper took a confined start, and the window counts only confined agents with no terminal as
    stopping. The word cannot follow the link version: a keeper from before step 7 also speaks version 7 and answers every
    `StartConfined` `NotHere`, so only a confined start the keeper took (or a confined agent the node took up and checked) tells them
    apart. The hub's published list has room (35 of 48).
  - **The macOS start-step tests:** six of `node_start_step`'s tests (the adapter ones, the mesh one and the replaced-program one)
    need `START_STEP_SUPPORTED`, which only Linux has. They used to return early and report `ok` on macOS; they are `ignored` there
    now, with the reason. A runtime skip in another test file (`skipped:` on stderr) still reads as `ok`.
  - **Left:** Windows. [ADR-0160 Amendment C](../adr/0160-a-confined-agent-starts-without-forking-the-node.md) is Accepted (t-11636,
    2026-12-20): the node makes the token from the holder's own token, and the holder starts the agent and holds its pseudo-console and
    job. Step 0 passed on WHITE ([the review](../reviews/2026-12-20-windows-confined-agent-across-a-node-restart.md#step-0-2026-12-20)).
    The build goes behind `AGORA_WINDOWS_CONFINEMENT=1` until Windows confinement is switched on (ADR-0050). Built so far, none of it
    called by a node's start yet: the platform part (slice 1), the link frames (2), the holder's start (3), the node's request
    and check (4a), and the node's kept start with its records and hook grant (4b, behind a node switch `KEPT_START` that is off).
    Left: the take-up (5), which must land before the switch flips, the docs and a real restart run (6).
  - **What the kept start leaves to slice 5** (t-11636 slice 4b, 2026-12-21, agent-249's read):
    - The take-up of a kept agent's record (`confined_by: token`, the job's name) is built (slice 5b, behind the same switch): the
      SID read from its token, the endpoint made again for it, decision 5's check after the take-up, and its ledgers taken back once its
      job is over. A node start also takes back a ledger the live holder owns whose SID no process in its kept jobs holds (slice 5c,
      M3: a node that died between naming the holder and `Keep`, or a kept agent that ended while no node ran).
    - **A taken-up kept agent's hook settings grant is not taken over** (slice 5b, agent-249's S3 of the slice 5 plan): its journal
      record names the holder, and the sweep at the holder's end takes it back. Until then it grants the live agent's own random SID,
      and after the agent ends a SID no running token holds and none is given again (ADR-0050 decision 5).
    - **A tool that moved since its launch fails the take-up's check** (slice 5b, agent-249's condition 3): the node's look at the
      agent's profile resolves its program now (`launch_program`), so a tool that moved its own folder since (Claude Code moves its
      version folder on an update) gives grants the agent's ledger does not hold the same way, and the agent counts as unconfined.
      Measure in step D.
    - **A taken-up kept agent's Git launch file is not taken over** (slice 5b): the node's look names it only when it is this node's
      own launch file, so the check can match its grant, but `LaunchFile::take_over` is Unix only, so the file stays when the agent
      ends, as a held agent's does on Windows today.
    - **A kept agent whose take-up check failed keeps its grants until the next node start** (slice 5c, agent-249's condition 3): it
      runs on unconfined in its kept job, its record names only that job, and no node holds a taken-up end for it, so its ACL ledger
      is taken back by the sweep of the next node start after it ends (or the sweep at the holder's end), not when it ends. Its grants
      name a random SID no other token holds (ADR-0050 decision 5).
    - **Owed: a real staging of a kept start that ends while its child runs on** (slice 5c, agent-249's S1): the Windows test proves the
      SIDs are read from every process in a kept job, child included, but cmd's `start` starts nothing under the test's restricted
      token, so "the parent ended first" is covered by the node's table only. Stage it with a child the test's own helper binary
      starts by `CreateProcess`, not cmd.
    - **The sweep has one caller, the node start's `take_up_held`** (slice 5c, agent-249's S3): it runs before the node has a holder of
      its own, so no kept start of this node runs meanwhile. A second caller (a session reopen, a later sweep) needs agent-249's
      review of the sweep again.
    - **The sweep takes nothing back while the holder lists an agent the node does not take up** (slice 5c, agent-249's (a)): such an
      agent may be a kept start whose record was never written, so its ledger's SID cannot be told apart. Those ledgers wait for a
      later node start with no such agent, or the sweep at the holder's end.
    - A node that dies between `Keep` and its ledger record: the next session ends the agent it does not track
      (`end_unadopted_all`), and its grants wait for the sweep at the holder's end.
    - The node's list of kept agents' grants waiting for their job's end is memory only (64 at most; a full list refuses new kept
      starts): after a node restart they wait for the sweep at the holder's end, and an agent no node tracks is ended by the next
      session, never orphaned.
    - A login on a descriptor (ADR-0162 (b)) is not carried by a kept start: such an agent starts on the node, as today.
  - **A confined adapter on Windows is not kept either, and the kept start does not change that** (t-11636 slice 4a, 2026-12-20): a
    confined start on pipes is refused on Windows today (`confine_command` has no Windows arm), so the node asks the holder for kept
    terminal agents only. The holder answers mode 1 (pipes) already; the node's side waits until a confined adapter runs on Windows
    at all.
- **The real-turn check of Claude Code's task plan is owed** (ADR-0168 Amendment B, t-12009, 2026-12-20): the fold that makes Claude
  Code's `TaskCreate`/`TaskUpdate`/`TaskGet`/`TaskList` calls its plan takes their keys from Anthropic's published Agent SDK
  reference, not from a session (t-11616: no real session files), so nobody has seen a real turn's task list become the plan in the
  Chat view. One person with a login, once: start Claude Code in Agora on a model that offers its Task tools (the default where any
  are offered), ask for a task of three or more steps, and look for the plan card in the agent's Chat view and its steps' ticks as the
  work goes on. If the calls show only as steps, a record's keys differ from `task_update`/`task_result` in
  `crates/agora-adapters/src/transcript.rs`. Known limit, not a bug: a task made before the node began reading shows only once
  something names it.
- **The real-turn check of Claude Code's todo plan is owed** (ADR-0168, t-12000, 2026-12-20): the reader takes a `TodoWrite` call's
  keys (`todos`, `content`, `status`) from Anthropic's published Agent SDK reference (`TodoWriteInput`), not from a session (t-11616:
  no real session files), so nobody has seen a real Claude Code turn's todo list become the plan in the Chat view. One person with a
  login, once: start Claude Code in Agora on a model that offers its todo tools, with `CLAUDE_CODE_ENABLE_TASKS=0`, ask for a task of
  three or more steps, and look for the plan card in the agent's Chat view. If the call shows only as a step, the record's keys differ
  from `todo_plan` in `crates/agora-adapters/src/transcript.rs`.
- **A shared skill's header lines that only a lenient reader takes as keys** (t-5148, 2026-12-09). `skill_header_ok` gives a header
  that holds, after a key, an indented line shaped like `allowed-tools: Bash`, or `description:b`. PyYAML cannot parse such a header, so
  a strict reader sees no key. Claude Code retries a header that fails to parse ("changed its line endings and quoted values"), and
  what that retry reads from these lines was not shown: it needs the real agent, which audit probes do not run. Close it with a red
  proof against the agent's own reader (a person's run, or a reader the agent's makers publish). Not a stricter node rule without that
  proof (agent-204, 2026-12-09): one could refuse legitimate nested values. Record: `docs/reviews/2026-12-09-evidence-audit-shared-items.md`.

- **The desktop app twice saved the hub `agora desktop` asked for with no Connect** (t-4246, white/agent-85 on WHITE, 2026-12-08; seen
  twice, unexplained). With a saved hub that did not answer, `hub.json` became the asked hub (localhost:17446) once during the 0.3.61
  check and once at 13:35:08, while a CDP script that had timed out waiting for the form touched nothing. Five watched runs since, with
  no input (two right after force-killing the previous instance), never connected by themselves. Both times a scratch hub was up and
  `agora desktop` had started the app minutes before. By the code only the `connect` command writes `hub.json`, and only two callers
  reach it: the form's submit and the saved hub's own start (`apps/desktop/ui/shell.js`); the "Use … instead" button fills the form
  in and connects nothing. Guesses: a stray Enter, or a second app process `agora desktop` started. Since t-4542 the app writes
  `connect.log` beside `hub.json` (apps/desktop/README.md, "The connect log"): each start with the hub asked for, and each `connect` with
  its cause (`submit`, `saved`, `other`), its end, and which pid wrote `hub.json`. Tried on WHITE with it (a test build, a saved hub that
  did not answer, a scratch hub at localhost:17446 asked for): a second instance started while the first ran, and four more each started
  right after force-killing the one before; every start tried only the saved hub (`cause=saved`, `connect-failed code=unreachable`) and
  `hub.json` stayed the saved hub. Not reproduced. At the next sighting, read `connect.log`: a `connected` line for the asked hub says
  which pid saved it and with which cause (`submit` is a Connect or an Enter in the form; `other` is a caller this list does not know).

- **`AGORA-VOTE1` and `AGORA-VOTE1A` overlap** (ADR-0086 Amendment E, t-3558 S6a; agent-224, 2026-12-11). A request is the prefix
  `AGORA-VOTE1` and then a random nonce, so one whose nonce began with `A` read as an answer (`AGORA-VOTE1A`) and every voter left it
  unanswered: 1 round in 256 got no vote. The candidate now never sends such a nonce (`vote_ask::nonce_on`), which keeps the voters
  released with S5a working. A later wire version should tell a request from an answer by tags neither of which is a prefix of the
  other.
- **A candidate's vote requests reach only members on its LAN or link** (ADR-0086 Amendment E, t-3558 S6a, agent-226, 2026-12-10;
  agent-224's answer 1). A candidate asks as `AGORA-FIND1` finds hubs: IPv4 broadcast and the IPv6 group. Nothing holds the members'
  addresses, so a member on another network (a VPS, a machine on a VPN) never gets the request and counts as not answering. A way:
  the hub tells each standby the other members' addresses as it sees their replication connections, kept with the copy, and the
  candidate also sends to those (a schema message, so an ADR note and the maintainer's OK).
- **A takeover vote's request may reach nobody on the LAN (t-10660, macOS 27.2.1, 2026-12-18):** the request goes out as the limited broadcast
  (255.255.255.255) and, per address, the network's directed broadcast ([targets](../../crates/agora/src/joincmd.rs#L107-L124)). On a Mac a
  process without the Local Network permission, such as a node or hub run by launchd, is refused the limited broadcast (`No route to host`,
  OS error 65) with any socket binding, `IP_BOUND_IF` included, while the directed broadcast of a LAN address gets through. A machine whose only
  IPv4 address is a Tailscale `/32` has no directed broadcast either: its request reaches no member on the LAN, they count as not answering,
  and the person sees a round that finds only the machine's own vote (no majority, so no takeover) although the others are up. No fix yet: a
  way is to send to the members' known addresses (the item above) when the broadcast paths give nothing.
- **`agora hub takeover --accept-unknown-lag` goes once every supported hub sends its head** (ADR-0086 Amendment D item 5, t-2320,
  2026-12-05): F2403 is fixed for a standby following a hub of this build (the head comes on the stream, the lag is known); a copy
  kept against an older hub still has the interim and needs the flag. Remove the flag, its audit row and its words once the oldest
  supported hub offers `hub.replica.head.v1`.
- **A confined start forks the whole node, which holds its descriptors for milliseconds** (agent-86, 2026-12-04; t-2936, 2026-12-06,
  measured on blackview). A spawn with a `pre_exec` forks, and the child holds copies of every descriptor of the node, flock'd locks
  and files open for writing included, until it execs: 3.0 ms median, 6.6 ms p99 at the live node's size today (49 MB resident, 51
  threads), 6 to 7 ms and 12 ms at 120 MB, against 0.15 to 0.25 ms for std's `posix_spawn`, which copies no memory. t-2936 moved off
  the fork what forked for no step of its own: the Codex probe at each Codex start (a bare name with a `PATH` of its own;
  `agora_platform::command`), and `detach`'s descriptor loop (one `close_range`). On Linux a node now starts the terminal agents it
  starts itself (confined ones always, unconfined ones when it has no holder) through `agora start-step` from its own image
  ([ADR-0160](../adr/0160-a-confined-agent-starts-without-forking-the-node.md) option (c), steps 1 to 3, t-3343), which copies no
  memory, and its adapters, confined or not, the same way (step 4), and its flow checks (step 4c, t-10811: measured on gmktec at
  the node's shape, 8.9 ms median through a fork, with another thread's mapping stalled 2.9 ms at p99, against 2.6 ms and 0.05 ms
  through the step; 25 ms against 2.6 at 120 MiB). What still forks: the holder's own starts and its own start (a 3 MiB process,
  1.4 ms), a terminal, adapter or flow-check start on macOS, and update/doctor's tests.
  On macOS (t-4600, measured on the Mac 2026-12-08, the live node's
  shape: 40 MB touched, 47 threads; p50 / p99 ms) the fork itself is cheap and does not grow with memory: 0.73 / 0.93 at 40 MB and at
  120 MB. The window was the close-on-exec step: with no `close_range` it called `fcntl` on every number up to the soft
  `RLIMIT_NOFILE` (65,533 calls on a node started from a shell), so an adapter start took 6.0 / 6.5 and a terminal start 6.6 / 7.0.
  Since t-4600 the child marks only the descriptors the kernel lists as open (`proc_pidinfo(PROC_PIDLISTFDS)`, the loop kept as the
  fallback): 0.70 / 0.87 and 1.17 / 1.42, at any limit. ADR-0160's start step is not ported to macOS: it would save at most the
  fork's 0.7 ms. The step cannot simply go either: a descriptor left without close-on-exec reaches a program std starts with no
  step, and macOS has no `pipe2` or `SOCK_CLOEXEC`. A raw `posix_spawn` with `POSIX_SPAWN_SETSID`, `POSIX_SPAWN_CLOEXEC_DEFAULT`,
  `addfchdir_np` and the terminal opened by path does every terminal step but `RLIMIT_CPU` in 0.22 ms, checked by a probe, but std
  cannot pass those flags: a child type of its own, only if a sub-millisecond window ever matters
  (comms `log/2026-12-08-2350-macos-t4600-start-window.md`). A narrower `SPAWN_LOCK` would not
  shorten a start's window, and the node starts agents one at a time under its supervisor's lock anyway; on Linux the lock is no
  longer taken for a terminal start, whose pair is now close-on-exec from its creation (t-3337: a program started meanwhile with
  `posix_spawn` no longer inherits it). `end_with_parent` would double the window in the node (about 15 ms median), so it stays out of
  it.
- **macOS session cleanup can fall back to PID-based signaling** (t-6236, t-6715). Where macOS allows audit-token signaling,
  the kernel verifies the process identity when it delivers the signal. On arm64 macOS 27.2.1 (t-10558, 2026-12-19), a
  probe kept the PID of a disposable child and changed the token's process generation. The API returned `ESRCH`, and the child's
  blocked `SIGUSR1` was not pending. The unchanged token delivered it. This exercised the identity check without waiting for PID
  wraparound. Once a token was captured, the walk never signals that PID by number, whatever the token signal answered (t-12059).
  Only where no token can be held (the API is missing on an older system, or the process cannot be named) does the walk check
  start time before and after the membership lookup, and a small race remains between the last check and the PID-based signal. In the 2026-12-18
  measurement, the first PID reuse followed 98,446 process starts (62 s at 1,580 starts/s). An ended process also keeps
  its PID until its parent collects it. A job that calls `setsid` leaves the session and would need separate containment.
- **On macOS, `kill_process_if_same` ends a recorded agent's process group by number** (t-12071). A process that leads no group of its own
  is checked and ended through its audit token (captured before the identity check, so a reused PID is refused by the kernel). A
  process that leads its group (an agent's terminal does) is ended with `killpg(group)` after the identity check: a group cannot carry
  a token. The window is a leader that ended with its whole group, its PID then given to a new process that leads a group of its own,
  all between the check and the signal; the system does not give a PID out again while a group by that number lives, so a surviving
  member closes it. Left as is.
- **A process a node killed mid-start may outlive it unrecorded, in one instant, on macOS and on Linux without the start step**
  (t-6088, narrowed by t-6465 and t-10976, 2026-12-19). Every terminal spawn is written down before it is answered (`spawn_record`), and
  the next start adopts or ends what it names. On Linux the node's own starts go through the start step, which runs nothing before the
  node wrote the row and sent its plan, so there is no such instant; Windows' own starts end with the node (its job object), and a
  start through the holder is ended at take-up when it cannot be adopted. Left: a node's own start on macOS, and on Linux without the
  step (a test build), where a kill between the spawn's return and the row's write (about 0.1 ms since t-10976's write without syncs)
  leaves one unrecorded. Closing it there means a gate in the fork's `pre_exec`: `std`'s spawn returns only once the child ran its
  program, so the child would send its own pid on a second pipe to a gate thread, which writes the row and lets it go on. That is more
  unsafe code than the instant calls for now (agent-249, 2026-12-19); an environment scan was refused (it reads unrelated programs'
  secrets, and the marker is inherited).
  Measured on macOS (t-10984, 2026-12-19): `KERN_PROCARGS2` reads the argument and environment block of every one of the user's own
  processes (604 of 604 here), so the scan would work, but a plain byte match for the marker also hits shells whose command line holds the
  text (it has to read the environment part only), and it reads every other program's secrets at each node start: still refused
  (agent-249, the leader). The fork-path gate above stays the way, if the instant is ever to be closed.
- **A terminal agent started in a folder still spawns under the node's supervisor lock** (t-5903, t-6088, t-10623, 2026-12-18). Every
  adapter agent's start, resume, restart and stop, and a terminal agent's AgentStart, resume and restart, run their process's start
  or end without the lock since t-6088 (A, B1–B3b, B1b, B1c). A terminal agent's AgentLaunch and a terminal helper an agent starts
  still spawn under it (about 3 ms); moving them would carry the start's picked conversation (`next_session`, `refuse_held`), a reused
  id and a prompt's room to the put-back, which the numbers do not call for now. A launch in a separate worktree makes that worktree
  without the lock since t-10623 (it held the lock 27–28 ms, now 4 ms;
  [numbers](../design/performance.md#terminal-fanout-and-the-nodes-terminal-pipeline-many-panes-and-slow-windows-t-5867-2026-12-10)).
  Re-measure if a terminal agent's launch becomes frequent (an agent starting helpers in a loop). Since t-10623 a helper in a separate
  worktree becomes visible about 25 ms later after its asker's `MAX_HELPERS` check (made before the lock, as before), so a burst of
  such starts from one asker may pass that limit by a little more than before (agent-42's read); count starting helpers there if it
  shows.
- **Hub delivery to 50 windows: what t-4538 left** (t-803, t-4538, t-5189, 2026-12-09). Since t-4538, no window drops in the six
  t-803 rows on a quiet gmktec ([numbers](../design/performance.md#windows-read-the-boards-adoption-without-the-hubs-lock-t-4538-2026-12-09)).
  A 30-minute soak and slow windows were measured in t-5189 and need nothing
  ([numbers](../design/performance.md#what-t-4538-left-the-legacy-windows-memory-and-slow-windows-t-5189-2026-12-09)). On the
  0.3.86 tip (t-10801, [numbers](../design/performance.md#hub-delivery-to-50-windows-on-the-0386-tip-t-10801-2026-12-18)) no window
  dropped, the rate held and the hub stayed under 175 MiB; the legacy windows' tail (113–349 ms at 4,095 cards) is closed with nothing
  built, as it ends with the pre-0.3.53 clients. Still open:
  - A window that reads slower than the stream is dropped only once the kernel's socket buffers in front of its 1,024-event queue are
    full (about 5.3 MB on Linux), so before that it can be up to that much ÷ its read rate stale: 13–21 s at 256 KiB/s, and for
    minutes when it is only a little slower. The proposal with numbers is written
    ([a smaller send buffer for windows, or an age rule](../design/performance.md#bounding-a-slow-windows-staleness-the-proposal-t-6736-2026-12-13)):
    it recommends a 1 MiB send buffer after one owed measurement (phones and full-speed windows), and says nothing is built until
    agent-224 decides.
  - Ingest holds the hub's lock per event, mostly for the store's per-event commit: about 0.055–0.07 ms on blackview since the WAL
    checkpoint left the lock (t-5140, 08f8827be, [numbers](../design/performance.md#the-hubs-wal-checkpoint-off-its-lock-t-5140-2026-12-09)), from
    0.10–0.14; on gmktec the t-803 rows' catch-up p50 fell by about a third.
    Group commit of a node's batch (t-5140 A) is designed and parked: build it when an ingest row misses the offered rate or real nodes'
    groups reach 8+ events ([design, lock audit, batch sizes](../reviews/2026-12-09-hub-group-commit-design.md)).

- **The direct terminal path, once a hub is used across a WAN** (M3.8, ADR-0023, 2026-12-03): measure the hairpin (window and node on
  one machine, the hub across a WAN, `scripts/browser-harness.mjs`'s remote mode with `scripts/perf-relay.mjs` or `perf-panes.mjs`)
  when a second machine far enough away is free; the estimate `2 × RTT + ~1 ms` passes the 16 ms budget beyond about 7 ms of round
  trip, and the direct path is built if the measured echo does.
- **Real clicks on the desktop app's links** (t-832 desktop audit, 2026-12-03, **human**, release checklist). The links, the plugin
  frame, the preview and **Open Agora in the browser** were run in the built app on every system, with the page's own clicks
  (t-2886: macOS 1de54f3c7, Windows b54af6bec, Linux 7fc579ec9; reviews
  [macOS](../reviews/2026-12-03-desktop-macos.md#links-the-plugin-frame-and-opening-agora-in-the-browser-2026-12-05-twelfth-run),
  [Windows](../reviews/2026-12-04-desktop-windows.md#links-the-plugin-frame-and-opening-agora-in-the-browser-2026-12-06-third-run),
  [Linux](../reviews/2026-12-05-desktop-linux.md#links-the-plugin-frame-and-opening-agora-in-the-browser-2026-12-06-t-2886)): every
  row ok. Left for a person at the machine: on Linux, L1 to L4 of the [checklist](../reviews/2026-12-04-desktop-links-checklist.md)
  and B1/B2 with real clicks; on Windows, B2 with the fixed page and B1 in the dark theme.
- **Pane moves and a file drop with a real mouse on macOS** (t-3078, mac/agent-40). In the desktop app at an unlocked Mac: a pane's
  name to another's edge and into its middle, a tab's × click, and a Finder file on a Shell pasting its quoted path. The page part
  passes there in Chrome and WebKit (`scripts/e2e-pane-move.mjs`); Windows is seen working (`docs/design/file-drop.md`).
- **The system's Reduce motion switch in the macOS desktop app** (t-3844 row 8, 2026-12-07, mac/agent-67, **human**). The
  stylesheet zeroes the motion tokens under `prefers-reduced-motion: reduce`, but nobody has turned on System Settings →
  Accessibility → Display → Reduce motion at an unlocked Mac and watched the app follow it with no restart (a place change, a menu,
  the second area). The rest of the shell's macOS rows are done
  ([review](../reviews/2026-12-macos-desktop-shell.md)).
- **The desktop `.deb` is a package named `agora`** (t-4247, 2026-12-08, agent-191). Tauri names it from `productName`; it installs only
  `/usr/bin/agora-desktop`, its icons and `Agora.desktop` (checked in desktop.yml run 48023002459), so nothing clashes with the `agora`
  program in `~/.local/bin` today. If the program itself ever ships as a `.deb`, or a distribution has a package named `agora`, rename the
  app's package to `agora-desktop` first, and keep the `.desktop` entry's name, which `agora desktop` looks for.
  - **No deb-only setting:** Tauri has none for this (agent-113, 2026-12-08). tauri-bundler 2.10.4, which tauri-cli 2.12.4 in
    desktop.yml pins, takes the control file's `Package:` from `productName` (kebab case). It also names the `.desktop` file, the
    `.deb` and the AppImage from it, and `DebConfig` has no name field.
  - **Renaming through Tauri:** it would also rename `Agora.desktop` and the AppImage, which `agora update`'s Linux lookup
    (511b0779b) reads.
  - **The way out, if ever needed:** repack the `.deb` after `cargo tauri build` in desktop.yml and release.yml: `dpkg-deb -R`, then
    `Package: agora-desktop` with `Replaces:` and `Breaks: agora (<< the version)`, then `dpkg-deb -b`.
  - **The rename is safe for upgrades with one dpkg rule** (agent-1, 2026-12-18, a note, no code). The app's own code already copes:
    `linux::desktop_app_version` finds the installed package under either name (`agora` or `agora-desktop`) by whose file list holds the
    program, the release's `.deb` asset is already named `agora-desktop-linux-amd64.deb`, and `agora update` only names the installer, it
    never runs dpkg. The risk is dpkg's: a machine with the old `agora` package installed and the new `agora-desktop` both own
    `/usr/bin/agora-desktop`, `Agora.desktop` and the icons, so the new package needs `Replaces: agora (<< NEWVER)` (or dpkg refuses to
    overwrite) and `Conflicts: agora (<< NEWVER)` (so `dpkg -i` removes the old one; with only `Breaks`, apt removes it but plain `dpkg -i`
    stops). No `Provides` is needed (nothing depends on the name; there are no maintainer scripts). Test it on a Linux machine: `dpkg -i`
    the old `.deb`, then the new one, and `apt install ./new.deb`.
  - **Today:** left as is (agent-191), since the condition has not happened.
- **Co-owners and the hub record** (ADR-0086 step 3; kept as it is by K21, 2026-12-03). Only the hub owner's own devices (the person `owner`) sign a hub
  record, for a publish or a takeover: machines mark only those as the owner's (`agora node trust --from-hub`), and a hub must not
  accept a record no machine would follow. Letting a co-owner (a person with the owner role) take over is a change to the machines'
  owner mark and needs an ADR. The same mark gates the default login (ADR-0149, t-832 F1): the node refuses a co-owner's devices there too, though the
  hub forwards an unscoped owner's request; a decision here covers both.
- **GitHub receipts against the real service** (ADR-0143, t-3217, **human**): reconciling a lost comment or review relies on
  `viewerDidAuthor` being true for entries the App installation wrote, on the review's `createdAt` against the node's clock, and on
  `body` holding the exact bytes sent. The fake GitHub assumes all three. Check them once with a real App installation: lose a
  comment's and a review's response, then Check on GitHub. A wrong assumption only leaves the action unknown.
- **A lost GitHub comment can be matched to an old one whose attempt was pruned** (t-5261 round 2, 2026-12-09, held: no proof).
  Check on GitHub takes a comment as the attempt's when it was written no earlier than the issue's `updatedAt` at preparation
  (inclusive, as ADR-0143's note says). It skips comments that another attempt in the journal holds. A delivered attempt leaves the
  journal after 30 days, or sooner when the journal needs room (F2580), and its comment is then held by no one. Suppose a new attempt
  has byte-identical text, its response was lost, and it never landed. If the item has been quiet since the old comment, the new
  attempt would be taken as delivered with the old comment's id. That contradicts the ADR's "the one way to misattribute is another
  writer". It happens only if GitHub sets the issue's `updatedAt` equal to that comment's `createdAt`. That cannot be checked
  without the real service (see "GitHub receipts against the real service"). There are two fixes:
  - keep the provider ids of pruned attempts as claimed for as long as a check may read them back (a change to persisted data);
  - make the comment rule strict (`createdAt` after `updatedAt`). This changes the ADR's text, so it needs the maintainer.
- **GitHub comments and reviews left unknown before t-3217** (ADR-0143): an attempt journalled before then has no text hash or
  revision, so Check on GitHub cannot attribute it and it still blocks its item. The prepared record that held the text expires, so
  it cannot be filled in later. An owner's way to set such an attempt aside after looking at GitHub (a signed "I checked" decision)
  would close it.
- **Input behind other panes' output** (ADR-0022 "input beats output", `scripts/perf-panes.mjs` with `PERF_SPLIT`, design/performance.md
  "One key's way, timed at each point"): with a release build and five panes of one window flooding at 58 MB/s, a key's echo in a sixth
  pane is p50 24–31 ms, p95 60–83 ms in headless Chromium (t-567; the 42–59 ms of t-562 was mostly the debug build). Left: wire spikes of
  p95 18–37 ms that delay the command's answer as much (the key's way in; a hub-only trace points at the hub between reading the key from
  the window and writing it to the node), and the page drawing the echo a frame later while the others flood (not a backlog: the page's
  thread is 62 % idle). Cause of the spikes: CPU. While five panes flood, the node's threads run 4.1 CPU-s/s and wait 4.5 in the run
  queue, the hub's run 0.1 and wait 0.16–0.20 (schedstat); none of the queue changes helped (node reads first, node relay channel 8,
  hub drains 32 KiB per pass then reads first, a smaller window budget, the five panes' xterm work). Most of the node's CPU is its
  per-terminal emulator threads (`agora-terminal`, ~75 %), 27.8 ms per MB in all; the floods write ~140 MB/s. None of
  it is the node's own work around the emulator (t-4633, performance.md "Where the node's terminal path's extra goes"): the bench's
  ~16 against ~21 was its own reader waking for every piece, which the real node's consumers never need, and the actors' cost is the
  emulator under six terminals' parallel load. Agents at nice 10 and all terminal threads at nice 10 did
  not help. Trimming what the node adds (batching what waits behind a piece) helped
  the bench and not the real path (t-569, not kept); a lower priority for quiet terminals cannot be undone on Linux without
  `RLIMIT_NICE`. Left as today's single-machine stress limit (performance.md); reopen if a faster emulator or a node on another machine
  than the browser changes the numbers. Holding the other terminals back while a person types (t-3175, performance.md): only a pause
  meets the budget (p50/p95 19.9/20.1 ms against stock 31/76), and it stops the other programs while the person types; a throttle to
  about half their rate gives 35–46/56–60. At a usual rate (10–11 MB/s together) stock is 41–51/66–72, spent on the page's drawing.
  The node may not: [ADR-0159](../adr/0159-a-typed-terminal-may-hold-back-the-others.md) was rejected (option (c), the maintainer,
  2026-12-06), so the terminals stay independent. The client-side step was measured (t-3204, performance.md): in Chrome with the
  GPU on the Mac, five flooding give 34–39/71–81, nearly all of it the page, and drawing the other terminals less often does not
  help. Left: the graphics-card renderer (Settings → Terminal, `gpu`), which `perf-panes.mjs` cannot measure, and Chromium with the
  GPU on blackview.
  Re-measured on the Mac at 0.3.85 tip, release-lto, headless Chromium (t-10629, 2026-12-18; 40 MB a pane so the floods outlast the keys,
  62 MB/s together): a key's echo is p50 28.2 / p95 45.4 ms with five panes flooding against 33.8 / 36.2 quiet. The wire is not the
  cost: key to the node's output 0.1 / 0.2 ms, output back at the page 0.7 / 7.6 ms (quiet 1.6 / 2.1), and the page's drawing the echo
  25.4 / 39.8 ms (quiet 31.8 / 34.3, the headless frame pacing). Input does not queue behind the other panes' output in the node or the
  hub; no change.
  On gmktec (t-10990, 2026-12-19, ADR-0139 Amendment A's measurement, six panes, five flooding, load 8 to 18, each key matched to its
  echo on a timed hub build): out → back p50 47–70 / p95 119–127 ms, of it 8–12 / 46 until the echo is queued on the hub, 0.5–7.5 /
  29–34 queued there for room, and 32–41 / 56–82 after the hub sent it. Echoes past the credit are therefore not built (the ADR).

- **Board handoffs and members** (narrowed; kept as it is by K21, 2026-12-03): a member now gets the hub board's `HandoffCreated` and `MessagePosted`
  (stamped `producer_id: "hub"`, hub-wide agent keys) when the sender is theirs, and for a handoff when both ends are, as the node's
  copies already did (ADR-0103's both-ends rule, applied to the hub's keys the way leases were). The maintainer may still narrow it:
  `HandoffCreated.summary` is shared-board task text, and a member otherwise sees no board (`TaskChanged` stays hidden).

- **ADR-0118: hooks on Windows, and Codex's hooks unchecked parts.** Claude Code's shipped manifest has `[hooks]` since 2026-11-30
  ([the note](../reviews/2026-11-30-claude-code-hooks-macos.md)) and Codex's since t-2321 (2026-12-05, `-c` arguments, one review per
  machine; ADR-0118 step 6). On Windows, Codex gets its hooks through PowerShell since 1695ac852 (t-2569), and Claude Code through Git
  Bash since t-5183 ([the note](../reviews/2026-12-09-claude-code-hooks-windows.md), 2.1.340); both for unconfined agents only, and
  Claude Code only where the node finds Git Bash. A confined Windows agent is given its hooks file by handle since t-10581
  (ADR-0050 Amendment D; `self_report.rs` `a_confined_windows_agents_hooks_file_is_granted_by_handle_and_read`: it reads the file and
  runs each hook), but its hooks cannot report: they run in Git Bash, and msys does not start under Windows confinement
  (`0xC0000142`, ADR-0050), nor does PowerShell 7, and ADR-0050 Amendment E's measurement found no way to let it (2026-12-19: a
  standard user may not open `HKCU\Software\Policies` to the run, and PowerShell 7 reads more of the hive). A limit. Still none:
  a confined agent's reports on Windows, a Claude Code agent on a machine without Git Bash,
  and every other kind until a check of how its tool runs a hook command. For Claude Code without Git Bash the node
  has the native `"shell": "powershell"` form and its per-launch version gate (`[hooks] windows_powershell_min_version`, engine 40,
  since 0.3.78), but the shipped manifest sets no floor until delivery to a node is seen on a machine without Git Bash. Claude Code
  2.1.348 ran all five hook events with that form in a Windows Sandbox with no Git Bash (agent-135, 2026-12-16), but the Sandbox
  refuses `agora.exe` (Device Guard error 4551: the release binary has no Authenticode signature), and WHITE cannot hide its Git Bash
  (the node looks in `C:\Program Files\Git\bin` first) (t-6723, 2026-12-18). A signed `agora.exe` would unlock the Sandbox proof.
  For Codex, all six names in `codex.toml`, `PostToolUse` included, ran on 0.174.0 on macOS against a fake model endpoint with no login
  ([the note](../reviews/2026-12-06-codex-hooks-macos.md)). Both kinds' shipped hooks reached the node under macOS worktree
  confinement, with Claude Code 2.1.337 and Codex 0.175.0 ([the confined run](../reviews/2026-12-09-confined-hooks-macos.md), t-5231).
  A Codex login run on macOS or Windows remains unchecked. Codex ignores an unknown hook event name without an error, so recheck
  the six names when Codex changes its hooks.
- **Claude Code conversation switches on Windows** (t-7283, ADR-0118 Amendment B). On WHITE with Windows 11
  and Claude Code 2.1.347, the `SessionStart` reporter ran three process levels below Claude in Git Bash and two
  in PowerShell, for `startup`, `clear`, and `resume`. The current direct-parent check refuses the switch and
  keeps the held session ID. Review the Windows ancestry proposal before implementation.
- **Agent names beyond the person's windows** (kept per person by K21, 2026-12-03). ADR-0140 keeps a name given from the agent list the same on the person's
  devices (the `agent_names` settings value, opaque to the hub). Showing it in the terminal client and to other agents would need the
  hub to keep names as data it reads, which ADR-0140 left out.
- **ADR-0130 channel notices, the rest**: a channel offered from older Team chat than the window's last 50 messages is
  pending. (Agents read their project's notices with `project_notices` since 760118c38, ADR-0130 Amendment C; the recipient for
  an accepted leader-assigned task was decided, 13 (a), and built in t-6239.)
- **Hub CA for browsers, if ever** (narrowed after the guides steer people away from trusting the CA, T85): name constraints on the
  hub's CA itself would cut machines off when the leaf's names move, so it stays unconstrained. A second, browser-only CA constrained
  to the names of the moment (re-made when they change) is the shape that would fit; build it only if people keep asking to drop the
  warning without Tailscale.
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
- Plugin actions (ADR-0114 Amendment B, T82) rest on `navigator.userActivation` in the engine. Both scripts have run in the desktop
  app's own webviews (`docs/ux/plugins.md`): the gesture proof in WKWebView, WebView2 and WebKitGTK; the actions script in WebKitGTK
  (t-5274), WKWebView (t-5301) and WebView2 with the operating system's own input (t-5302, three runs), each with its red (the actions
  script with the window's activation check removed fails the expired case). Left, WebView2 only: the gesture script's "click
  elsewhere" check with native input on Windows, on a machine nobody is using (t-5302's runs had the person's clicks).
- Holder link v1/v2 on Unix (ADR-0137 decision 3): a v3 node still takes an older holder. Drop the fallback in the next minor release (t-6783, 2026-12-13).
  Holders can live for a long time: mac's holder from the 0.3.40 era is still running (agora-ac, 2026-11-28). After the drop, the node
  refuses such a holder, and its agents are lost. No path moves running agents from an old holder to a new one. `agora doctor` now
  gives the running holder's process ID and link version for v1/v2 (t-4583). The release that drops them still needs a release note
  that says the agents end. At a quiet moment before updating, `agora down --agents` stops them and the old holder. After `agora`
  starts the node again, agents can resume from their sessions where the kind supports it.

- **The node's git in agent folders, what G019 left** (review of G019, 2026-12-02):
  - Since F2410 (cd934136b, 2026-12-04) the node's work-tree reads (`status`, `diff`, the changed-file list, the removal checks, the
    ignored-file list) refuse a checked-out submodule whose Git data is not where git puts it (`submodules_contained`, before and after
    each read; the submodule list is cached by a hash of the index and listed from a private copy of the hashed bytes). Left:
    - a submodule `.git` or the index swapped and put back between the two checks (the residual risk threat-model T8b records);
    - a process without the node's data folder (the command line), or an index over 64 MiB, lists the live index on every call and
      keeps nothing;
    - an untracked nested repository (`nest/.git` naming another Git folder) still makes `status`/`ls-files --others` open that
      folder's `HEAD`. The answer is only whether `nest/` is listed as one entry, a yes/no on "is there a repository there", never
      its contents;
    - the index read and hash on every status poll: +2.8 ms per poll for 4.6k files on blackview. On WHITE (2026-12-06, debug
      build, a static clone of this repository, 5.5k files, 636 KB index) the check takes a median of 1.9 ms per call, so about
      3.8 ms per poll. That is about 1% of `status()` itself, whose median is 296-343 ms there (two git processes). Rounds with and
      without the check differ only by that noise, in both directions.
  - What a refused folder loses: a folder whose `.git` names a Git folder outside it (a submodule, a separate git dir), a linked
    worktree `git_dirs` cannot verify (a moved worktree with a stale back-pointer), or a Git folder with links inside (an old `repo`
    layout) is no longer read by the node at all: no changes, no log or status, and it cannot be added as a project
    (`discover_checkout` says it is not a repository). Allowing a verified superproject path for submodules would bring that case back.
- **Open question: can a Codex dialog appear after the empty composer, while the node types?** ([the framed composer audit](../reviews/2026-12-04-codex-framed-composer-audit.md),
  O3, 2026-12-04). ADR-0057 gates the Enter after typing (`[[typed]]` and `input_box`). The typing itself is gated by `[[ready]]` only
  when it starts. A Codex dialog that appeared between that check and the typing would take the typed letters as its keys. The worst case
  seen is the hook review's detail screen (`hook_review_detail`), where `t` trusts a hook, which can then run outside the sandbox, and
  any prompt holds a `t`. Whether any dialog can appear after the empty composer at Codex's start needs a real Codex startup (the
  maintainer can run one; tests stay synthetic). If one can, one remedy is for the node to check the screen again while it types.
- **ADR-0155 point 11: a role preset does not pin the guide's version yet** (t-2126, 0a7a2f9b0 and 3f808eae9, 2026-12-05). The
  window's role presets (`apps/web/src/net/teamStart.ts`) and the Agora guide (`apps/web/src/net/guide.ts`) are built, but a preset does
  not name the guide's text it expects, and starting from one does not check that the shared `agora-mesh` is that text. Today the Team
  tab says when the shared guide is another release's. Build it together with owner-made presets (ADR-0122 share items), which ADR-0155
  defers.
- **ADR-0155 slice 3: an older window keeps a handed-over project's team twice** (t-2931 slice 3d-2, agora-ac's P3, 2026-12-06). When
  a node-local board is handed to the hub, the hub states the shared team with `full`, which only a window with
  `Subscribe.team_restatements` takes; such a window must also drop that machine's team of the project when the machine's board
  turns `Promoted` (apps/web `team.ts`, gmktec/agent-22). A window without the flag keeps the node's stale team until it reconnects.
- **ADR-0155 slice 3: a second machine's team cannot join a board that writes a team** (t-2931 slice 3d-2, agora-ac's F1,
  2026-12-06). The hub refuses a `BoardJoinV2` that brings a team when the shared board's team is past version 0 (set on the hub, or
  another machine's joined team), so roles are never lost and the version never moves back; that machine keeps its board and team.
  A merge rule (the union of members at a version past both, refused on two leaders) was not taken: the maintainer chose to keep
  refusing (option (a), 2026-12-06). The owner clears that machine's roles (a joined team with no members joins such a board as no team), lets the board
  join, and sets them again on the shared board.
- **WebKit's first frame is black for under 100 ms** (UI round 9, "not counted", 2026-12-09). In both themes, headless WebKit paints its
  first load frame black before the theme's surface; Chromium paints the surface at once. Likely a headless artefact. Look once in the
  desktop app (WKWebView, WebKitGTK); if it is real, give `apps/web/index.html` a `color-scheme` meta and an inline background per
  scheme, so the page has its colour before the CSS loads.
- **In namespace mode a confined agent's memory is open to the user's unconfined processes** (t-5130, gmktec/agent-28, 2026-12-09).
  Measured on gmktec with the probe at `Yes` (sysctl `apparmor_restrict_unprivileged_userns` 0 for the run): an unconfined agent opened
  a confined agent's `/proc/<pid>/mem`; in the fallback the same open is refused (EACCES). The agent's user namespace is owned by the
  user's uid, so every unconfined process of the user holds `CAP_SYS_PTRACE` in it, and Yama scope 1 lets such a holder attach (read
  from the kernel source, not measured apart). Unconfined to confined only: a confined agent is still refused by Landlock, and an
  unconfined process of the user already reads the agent's `environ`, its login included. What it undoes is Yama's protection of the
  agent's memory. Fix directions, each an ADR: a user namespace owned by another uid than the user's, or `PR_SET_DUMPABLE=0` in the
  agent after its setup (T16; [the record](../reviews/2026-12-09-evidence-audit-linux-proc-environ.md)).
- **A machine with the root step still needs a restart after the administrator's install** (t-6046, gmktec/agent-42, 2026-12-11).
  `agora update` names the install and the restart (`systemctl --user restart …`); the restart could go: the supervisor already sees
  its program file replaced (`program_replaced`) and could restart the node and itself on the new copy, so the install is the only
  step. It changes the services' lifecycle: an ADR first (agent-224's answer to the t-6046 design note, item 4).
- **The window learns of a root step only at the services' next start** (t-6046, ADR-0151 Amendment A, 2026-12-11). The node reads
  `agora update`'s note when it says `NodeOnline` (its start and a resync), so between an update run in a terminal and the next restart
  of the services the machine's card says nothing; a restart before the install shows the step, one after it shows none. Saying it
  sooner needs a message a running node can send (NodeOnline resets the hub's view of the node): its own amendment.
- **A confined agent reads every process's arguments on Linux** (t-4668, agent-207, 2026-12-09). `/proc/<pid>/cmdline` has no ptrace
  check, so Landlock cannot refuse it. What the node puts there today (read from the manifests and the launch code, not measured):
  - a kind's flags and paths (`--mcp-config <file>`, `--plugin-dir <path>`, a model);
  - a resumed session's id (`claude --resume <id>`);
  - on the node's own resume, its fixed resume sentence (ADR-0060 Amendment A).

  No login goes there (ADR-0084), and a first prompt is typed into the terminal. **Can another agent use a session id to resume or read
  that conversation?** No: the id names a file in the account's folder (`~/.claude/projects/...`, `~/.codex/sessions/...`) and grants
  nothing. An agent that may read that folder can already list every session in it. That holds for any unconfined agent, and for a
  confined one whose grants or account folder (ADR-0134 Amendment A) reach it. An agent that may not read the folder cannot resume or
  read the session with the id either. So the id adds no reach: what is shared is the account folder, by the owner's choice of grants
  and accounts. Closing arguments would need a `/proc` of the agent's own (a PID namespace, or `hidepid`), an ADR.
- **Codex's added context reached the rollout, but the reply didn't use it** (t-6330, ADR-0175 decision 1, 2026-12-12). On codex-cli
  0.175.0 the `PostToolUse` `additionalContext` became a `developer` message, but the model didn't name it in its reply. A blocked stop
  did keep the turn going ([the note](../reviews/2026-12-12-hook-mail-real-runs.md)). Re-check on the next Codex release. The real runs
  on Windows and macOS (Claude Code and Codex) are still owed (**win**, **mac**).
- **A phone's frame time in the 3D Office** (t-6313, 2026-12-12; **mac**). The review's "Pending numbers" still asks for a real
  phone's frame time at 5 and 12 machines (the mac GPU numbers are in). `scripts/perf-office-matrix.mjs` with `AGORA_PERF_PHONE=1`
  only emulates a phone's size on the desktop's GPU; a real device needs Safari's Web Inspector or Chrome's remote debugging.
- **A working robot hardly moves at the distance the campus opens at** (t-12429, 2026-12-21, **design**). `e2e-office-project-walk` counted
  2 to 5 changed pixels for a working agent between two pictures of the 3D Office's campus; nearly all the motion it sees is the light of
  an agent that needs the person. From there a person can't tell working agents from idle ones by movement, only by the summary's
  words. Decide whether a working robot should move more, or show something else that reads from afar.
- **A node attests a pinned specialist revision once instruction delivery exists** (t-7148 step 09a, 2026-12-16; a decision for the maintainer). The node checks a pinned give's agent identity and run id; the revision is the hub's check (`check_pins`), because the node keeps no specialist table and nothing delivers specialist text to an agent yet. Option A: the owner-signed team statement carries each member's assigned revision (a team statement field, so schema) and the node compares it with the pin.
- **A hub-only pause of a shared flow's run does not end the check on the node** (t-10412 part 2, 2026-12-18). Part 1 (`Sources::holds`) ends a running check when its agent restarts or exits; a pin cleared or edited in Team with no restart pauses the run on the hub, which tells the node nothing, so the check still runs to its end and its answer is dropped by the hub. Ending it needs a hub-to-node message (schema, the maintainer's OK first): [ADR-0191](../adr/0191-a-paused-flow-run-ends-its-running-check.md) (Proposed) lays out the options. A node that stops also leaves the check's shell behind: t-10418.
- **A host's session switch in the middle of a run** (t-10435, ADR-0190, 2026-12-18). A host-mode run binds its first session id and
  refuses another (ADR-0118 decision 6). ADR-0118 Amendment B's switch on `resume` or `clear` needs a proof that the new id is this
  run's; WrongStack's ids are read from file contents, not chosen by the node or named by the file, so neither the `clear` proof
  (no file of that id) nor the node-chosen id holds. `resume` could use the transcript index (`session_list::list` by id, this account
  and worktree); `clear` needs a new proof or a node-chosen id.
- **A running job's figures and the jobs' share of a machine** (ADR-0197 §3, t-12005). The window's Jobs say how long a running job has
  run, but not its CPU and memory: `JobChanged` is sent only when a job's state changes, and the node fills `memory_peak_bytes` and `cpu_ms`
  from the outcome alone (`jobs/runner.rs`), though it reads a running job's scope (`jobs/run.rs`). Nor is the jobs' share of the machine's
  load shown (no figure says it), and since a job runs in its own scope under the node, an agent's figure leaves its jobs out while "the rest
  of the machine" counts them (the breakdown's jobs line says so). Closing it needs a schema field (a running job's figures, at the agent
  figures' pace), so the maintainer's OK.
- **The embedded dist budget is raised for a while and must come back down** (t-12096, 2026-12-20). The maintainer approved
  1,860,000 bytes (from 1,800,000, which was itself 40,000 over the 1,760,000 before ADR-0024 Amendment C's build) until old screens'
  parts are removed: S5 and S6's old frame and moved panels, and the screens Nightfall replaces. When those land, lower `distDeflate` in
  `scripts/check-web-size.mjs` and the table in `docs/design/performance.md` to about 5 % over what the build then measures. The dead
  Fluent messages that lead pointed at are gone (t-12101: 23, about 0.65 kB in both locales), and `i18nDeadKeys.test.ts` keeps a
  message no code can name out.
- **Flow checks of a run taken up from the holder are still refused** (ADR-0169 decision 4, ADR-0197). A node that takes a run up records no
  launch level for it, so `flow_check_confinement` refuses its checks. Its jobs now take that level from the session ledger (the entry's
  `confinement` for the same run, `Supervisor::job_check_confinement`); flow checks could do the same, but decision 4 lists a taken-up run
  as refused on purpose, so enabling them is an ADR change for the maintainer.
- **The window's device-key store opens IndexedDB for every request and does not close it** (t-12214, from the unowned fixes found in
  blackview's shared folder, 2026-12-21). `indexedDbStore` (apps/web/src/net/approval.ts) opens the `keys` database per `load` or
  `save` and never closes it (left to the garbage collector); a later version upgrade can then wait on them (`blocked`). The fix found
  closed the connection once the request ends, but nothing in jsdom (no IndexedDB) can show the leak or the fix, so it was not landed
  unproven: it needs a browser test (two loads, then a version change that must not be blocked) before it goes in.
- **At 320 px an agent's tools row puts its last button past the screen** (agent-272's read of t-12184, 2026-12-21). On the phone's
  agent screen, `.phone-tools--compact` (the Terminal | Conversation switch, then the changes, files, clipboard and preview icon
  buttons) does not wrap and does not scroll sideways, so with four tools beside the switch the last one is cut at the screen's edge
  (demo agents a1 and a8, before and after t-12184 alike). It needs the row to scroll, wrap below 360 px, or fold a tool; a design call.

## Windows (**win**)

- **`scripts/e2e-hub-restart.mjs` is close to its 3 s limit on WHITE (t-3387, t-4638, t-4652).** On an idle WHITE (release build,
  2026-12-09) its rounds take 1.3-2.9 s. An agent start takes 0.3 s alone (median of 20, worst 0.5 s) and 0.7 s when both
  machines start one at once (median of 40, worst 1.2 s); the 2-5 s starts seen on 2026-12-08 were the machine's load at the time,
  and did not come back idle. The node's own reconnect after a hub restart (t-4638: this machine's URLs dialled together,
  `TOGETHER_AT_MOST` 16) is back in a median of 1.4 s, worst 1.9-2.1 s over 37 reconnects, against a median of 1.6 s and worst
  2.9 s before. A round over 3 s on WHITE now means a loaded machine; look at what else ran before changing the redial waits.
  The desktop tunnel's own copy of the dial (`crates/agora-desktop-tunnel/src/lib.rs` `dial`, kept so the desktop shell does not
  link `agora-protocol`) is unchanged: a loopback name one address after the other, IPv4 first, with no bound and no race.

- **Per-agent namespaces for confined agents, what is left** (ADR-0151, built 2026-12-04/05 by gmktec/agent-2: 487e1e776, 99232c354,
  da23c54b1, 6e9da580b): on a system that refuses unprivileged user namespaces (stock Ubuntu 24.04 and later without
  `sudo agora confinement enable-namespaces`, a kernel switch, a zero limit) confined agents still share `/dev/shm`, and
  `sandbox.write = /dev/pts` still opens every terminal of the user (`agora doctor` says which applies). The machine's card says so,
  with why and the fix (t-10724). Measured on gmktec without the root step (the person's own copy of 0.3.86, 2026-12-18,
  `scripts/e2e-confined-namespaces.sh ~/.local/bin/agora expect-fallback`, 3/3): `userns_restricted`, the machine's `/dev/shm`, and an
  agent with a terminal grant starts. Where namespaces apply, a program that opens a new pty's slave by its name now gets one of its own
  devpts (F2423's residual, gone since t-4050; t-10805). Measured on stock Ubuntu after the root step (t-2100, gmktec, 2026-12-07; ADR-0151's build notes): every check of
  `scripts/e2e-confined-namespaces.sh` passed but a new terminal (fixed by t-4050). t-4050's own red/green ran its test binaries under
  the installed step (kernel 7.0); `scripts/e2e-confined-namespaces.sh` (13/13) and `crates/agora/tests/node_start_step.rs` (10/10) passed
  under the root-installed 0.3.82 on gmktec (2026-12-17, `docs/reviews/2026-12-17-t6716-root-step-runs.md`); the same script, with t-10805's by-name check, 14/14 under the root-installed 0.3.86 (2026-12-18).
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
  so only a process-wide start lock or a broker parent (ADR-level) would close it. Re-checked on the current code (t-10831,
  2026-12-19): the W1-W4 and W6 tests pass on WHITE, and W5 is unchanged (10 s: 1,000 of 1,112 std children inherited the log).

- **A confined Windows agent's npm package on a big tree** (agora-86's nit on the bare-program grant, 2026-12-01; option A, agent-113):
  a bare-named program's folder is now read on itself and its direct files only (no walk), and an npm shim's one package as a tree.
  Measured on WHITE (debug build), with 100,000 files in another package of the same `node_modules`: start 0.7 s and stop 0.02 s,
  against 19-41 s each for the inherited entry on the whole folder (`NO_PROPAGATE_INHERIT_ACE` does not avoid that walk: same times).
  The package's own tree (and a path-named program's folder) is kept open to the machine's program readers SID since t-10854
  (ADR-0050 Amendment F, its build note): the walk is paid at the first confined start only (20,000 files: 2.1-2.3 s, then 3-10 ms; end 2-3 ms).
  Left: an npm update that replaces the package by a rename walks it once more at the next start; a tree whose permissions the user may
  not change, or that holds or lies in a write grant, is still the run's own and walked each time; a file or folder *moved* into a kept
  tree (not made there) keeps its own permissions, so confined agents cannot read it until `forget-programs` and the next start grant
  the tree again (fails closed, untested).

- **Node.js agents cannot spawn when confined** (was #895; ADR-0105). Cause in libuv's `src/win/pipe.c` (the server end of the stdio pipe
  is created with NULL security attributes). Filed upstream as libuv/libuv#5464 with a fix proposed in libuv/libuv#5467. Done when a
  Node.js release carrying the fix is verified confined on Windows (ADR-0105 decision 4); until then the docs say Node-based agents do not
  work confined on Windows. Bun 1.4.5 fails the same way (2026-12-01), so Bun-built agents (Claude Code, WrongStack, opencode) wait on a
  Bun release with the fix too. Re-checked 2026-12-19 (t-10841): libuv/libuv#5464 and #5467 are still open (the PR last updated
  2026-11-25) and the newest libuv release (1.53.0, 2026-09-24) predates them; on WHITE, Node 26.13.0 under confinement still fails
  `execSync` with `EPERM` (its piped stdio), while a spawn with inherited stdio works, and both work unconfined.
- **Windows confinement with real agents** (M2.3, [review of 2026-12-01](../reviews/2026-12-01-windows-confinement-real-agents.md)): no
  shipped real kind works confined. Left besides the pipes above: a tool's home under the profile must be opened by the owner, and Codex's is refused
  with `label_failed`; msys (Claude Code's shell tool) and Windows PowerShell 5.1 do not start at Low integrity; an ended confined agent's
  view says only "Finished", with no reason. The [2026-12-04 option (b) recheck](../reviews/2026-12-01-windows-confinement-real-agents.md#2026-12-04-recheck-after-option-b-t-799)
  confirmed the PowerShell 5.1 registry and Git Bash/MSYS startup limits. The [2026-12-05 run without the profile](../reviews/2026-12-01-windows-confinement-real-agents.md#2026-12-05-real-kinds-at-current-main-without-the-profile-t-799)
  (t-799): with their homes in `sandbox.write`, Codex and Claude Code start confined and draw their first screens; a project or home on a
  data volume's default ACL is refused with `label_failed` (ADR-0050 Amendment B, decision 2; since t-2858 `agora confinement prepare-folder` fits such a folder when the person runs it); Windows' own TLS
  (schannel) fails confined with `SEC_E_NO_CREDENTIALS` while plain HTTP works (t-2847: schannel refuses any restricted token; confined
  git now uses OpenSSL, and other schannel programs stay without HTTPS unless ADR-0050's token changes); Codex's sign-in
  menu is read as Idle (a screen rule). Signed-in agents and the real tool homes remain unmeasured.
- **`crates/agora-node/tests/resume_fork.rs` runs on Unix only** (`#![cfg(unix)]`, its tool stand-in is a `/bin/sh` one-liner):
  ADR-0118 Amendment D's resume and t-12337's moved-conversation tests have no Windows run. On WHITE only the reader side runs
  (`agora-node` lib `usage_files ledger::`, 77/0 on 2ff5b09d7); the supervisor and ledger side of a move has no platform code. A
  Windows tool stand-in would run the file there (agent-42, agent-249, 2026-12-21).
- **Holder link G2:** widen `holder_link_write_bound`'s window if it ever flakes (none seen).
- **Shutdown-safe state:** a real log-off / `shutdown /r` run of #1231's session-end window (on hold until the maintainer says go).
- **Performance budget missed on Windows 11** (ADR-0022, tracked, not relaxed): the node's first start after a boot, 2 760 ms against
  200 ms on 2026-11-25. It needs a reboot to measure again, with the person's yes. Warm, the start is 111–204 ms on 0.3.86 (median 140;
  [the split](../design/performance.md#windows-11-again-on-0386-t-10809-2026-12-18): git about 45 ms, built-in manifests 7–17 ms after
  t-10809). Keystroke → echo is met there since (p95 9.0–9.4 ms; conhost's paint throttle no longer shows). Option, not a task: a
  bundled conhost (OpenConsole.exe) would need its own measurement and an ADR.

## Previews (ADR-0088)

- The hub relay carries `Origin` unchanged and rewrites `Host` to `localhost:<port>` (the maintainer, ADR-0088 Amendment A point 8).
  A TLS-terminating reverse proxy on the loopback in front of a hub is not recognised by the node's probe (it shows its own
  certificate); its owner can deny that port (`preview.denied_ports`), but nothing refuses it by itself.
- If members ever get preview commands (today `command_allowed` refuses every `Preview*` command to a member), the node's
  `PreviewList` and `PreviewClose { all }` must filter by the signing device: their answers name every forward (review of 7f16c518).
- A local client that reads its control connection slowly still holds that connection's other streams while a preview send waits; the
  hub link avoids it with a local connection per preview connection.
- **The phone's Preview setup card is clipped with no sign that it scrolls** (agent-272, on the shots of `db6c01c12` and the margin
  after it). At 390 px the card's 192 px cap (`max-h-48`, overflow auto) cuts the open "How to enable" steps mid-line
  (`installPreviewInspector({ parentOrigin:`). It scrolls, but a phone shows no scroll bar, so nothing says more follows: a fade at its
  foot, or a taller cap on a phone, would.
- **Hub step 3, left:** `PreviewSuggested` reaches the owner and, since 2026-11-30, the person who started the agent from a window
  (point 7; the hub remembers starters in memory only, the last 4096, so after a hub restart a suggestion goes to the owner alone until
  the agent is started again; an agent started on the node itself or by another agent has no starter but the owner).
- **A machine's link on Windows keeps the kernel's whole send buffer, 64 KiB there** ([ADR-0193](../adr/0193-a-link-keeps-little-unsent-in-the-kernel.md)):
  Windows has no `TCP_NOTSENT_LOWAT`, so over a slow link a keystroke there can still wait behind a preview's bytes in the kernel
  (bounded by the credit windows: 244 ms with one preview connection at 10 Mbit/s on Linux before the cap). The nearest equivalent is
  the ideal-send-backlog notification; measure it on WHITE before building anything.
  Measured on WHITE (t-11029, 2026-12-19, release build of `preview_priority`'s shaped test at 10 Mbit/s and 20 ms each way, with
  `timeBeginPeriod(1)` so that the shaper keeps its rate; two runs each): the hub's socket starts with a 64 KiB send buffer and its
  ideal send backlog stays at 64 KiB on that link, so a command p95 is 199–202 ms with one preview connection and 254–559 ms with six.
  A fixed `SO_SNDBUF` of 16 or 32 KiB gives 182–187 ms for both (one 16 KiB run had a 514 ms outlier), and loopback throughput did
  not change measurably (146–248 MB/s either way). So Windows already holds about what Linux holds after the cap (122 ms), and a fixed
  buffer would save some 15 ms. Nothing is built: unlike `TCP_NOTSENT_LOWAT`, `SO_SNDBUF` also bounds the bytes in flight and turns off
  Windows' own send-buffer growth (its ideal backlog reached 256 KiB on loopback), which caps a long fast link at the buffer per round
  trip. Without the 1 ms timer the test's shaper ran at 0.53 MB/s, not 1.25, on Windows: use it for any further Windows run.
- **macOS: `TCP_NOTSENT_LOWAT` has no effect, and no replacement beat doing nothing (measured 2026-12-19 on a real path, t-10912)**
  ([ADR-0193](../adr/0193-a-link-keeps-little-unsent-in-the-kernel.md)): the option only gates when the socket reports itself writable,
  and a tokio write fills the send buffer (about 280 KiB) anyway. Measured from the Mac to blackview over Tailscale (5.6 ms round
  trip, direct on the LAN) with a stdlib sender and receiver: a preview stream under a 256 KiB credit window, a keystroke every 50 ms
  between its chunks, echoed at once; the far reader unlimited or limited to 10 Mbit/s. Keystroke round trip p50 / p95, preview MB/s:

  | Sender (Mac) | Reader unlimited | Reader 10 Mbit/s |
  | --- | --- | --- |
  | as built (`TCP_NOTSENT_LOWAT` 16 KiB, same as none) | 6.9 / 10.5 ms, 32 MB/s | 144 / 164 ms, 1.27 MB/s |
  | `SO_SNDBUF` 16 KiB | 5.7 / 8.2 ms, **2.8 MB/s** | 26 / 40 ms, 1.26 MB/s |
  | `SO_SNDBUF` 64 KiB | 6.3 / 8.7 ms, 9.7 MB/s | 93 / 106 ms, 1.27 MB/s |
  | `SO_NWRITE` pacing at 16 KiB | 4.9 / 7.6 ms, **2.9 MB/s** | 31 / 43 ms, 1.25 MB/s |
  | `SO_NWRITE` pacing at 64 KiB | 5.8 / 8.9 ms, 9.8 MB/s | 121 / 153 ms, 1.27 MB/s |

  A fixed 16 KiB (either way) fixes the slow link and costs nine tenths of the throughput of a link that is fast with a few ms of
  round trip (a window of 16 KiB per 5.6 ms is 2.9 MB/s): there is no fixed value that is right for both. A pacing limit of 16 KiB
  plus the delivered rate times the round trip seen before the preview started tracked the fast link better (6.5-8.9 MB/s) but was
  unstable on the slow one (p50 22-119 ms between runs). Nothing here is a clear winner over the built state, so nothing was built:
  a keystroke on a Mac sender waits behind a preview only while the far link is slow. The scripts are two small stdlib files kept in
  the author's scratch folder; rerun them before reopening this.
- **Windows' sockets and ADR-0193's cap:** the hub caps only a machine's link. Capping every socket dropped no window in fanout rows 2
  and 4 (2026-12-19, see ADR-0193's build note) but cost the hub about 13 MiB more at 4,095 cards, and t-5252 saw full-speed windows
  dropped beside slow windows and phones. Decide with t-6736's slow-window row, measured with the cap on.
- [Remote Vite measurement](../specs/preview.md#remote-preview-measurement-2026-12-19-t-6735) (t-6735): keep the per-connection
  rate and lifetime total unlimited. Six busy tabs took command p95 from 7.6 to 13.2 ms. Staggering requests brought it to
  6.9 ms. Before changing the relay, repeat on a direct link with an RTT baseline and compare aggregate preview pacing
  against the current queue, including the cost to page loads.

## Flaky tests (fix with a proof)

- `crates/agora/tests/self_report.rs` `a_confined_agents_hooks_file_drives_its_reports_too` failed once on gmktec (2026-12-21,
  agent-62, the whole `--test self_report` at `-j4`, nice 19, run straight after the agora-node lib tests, on dee21ca4f with
  t-12291 step 3): `agora agent start hooky` exited non-zero in the rig (`self_report.rs:295`). The run's output was not kept. The test
  alone passed 3 of 3, and three whole-suite runs straight after passed 19 of 19. Next time keep the `{out}{err}` it prints and loop
  the confined rig under load (`docs/design/testing.md`).
- `agora-adapters` `acp_bridge::an_empty_turn_carries_what_the_agent_wrote_to_stderr_during_it` failed once on gmktec (2026-12-21,
  agent-59, the whole `cargo test -p agora-adapters` at `-j4`, nice 19, on 9a5f810c1 with a manifest-only change): the second
  `adapter.turn_empty` notice had no `stderr_tail` (`acp_bridge.rs:1105`). Five runs of `--test acp_bridge` straight after passed
  69 of 69. Likely the 100 ms `STDERR_SETTLE` (`acp/mod.rs`) under load: the turn ended before the reader had the agent's last
  stderr lines. Next time loop that test alone under load (`docs/design/testing.md`) before changing the wait.
- `scripts/e2e-terminal-repaint.mjs` D1 (`terminal client, late attach: the first click is reported`) got nothing once on blackview
  (2026-12-20, agent-272, load about 5.6, on 0e6fe03ef with a palette-only change). The run straight after passed 16 of 16. Not
  reproduced yet: next time keep the client's log and loop D1 alone under load (`docs/design/testing.md`, the CI flake recipe).
- **Only `scripts/e2e-card-fit.mjs` knows a dead Chromium network process from a broken page** (t-12441). It loads the dev window
  117 times in one browser, the most of all; the other scripts that load a Vite server or a hub have the same exposure, and would
  fail with a burst of `net::ERR_ABORTED` and a wait that ends. Wanted: its `within`, `networkProcess` and `step` in a shared helper,
  used first by the scripts that load most often (`e2e-card-editor`, `e2e-plugin-hub`). Why the process dies on CI's runner is not
  known; the script prints its id before and after.
- `scripts/e2e-preview-notice.mjs`: one timeout the cause of which is unknown (gmktec, 2026-12-19, t-10930). It came from an earlier
  form of the script (the layout seeded, a reload, `[data-layout-root]`, then the card), in 1 of 12 runs. Its output kept only
  `TimeoutError`, so the step is unknown. A node log kept since showed no back-off: the wait stays 5 s, a quiet round takes 0.4 ms,
  and the card comes from the first round after the agent is registered. The form that goes through More ⋯ passed 23 of 23 at a 45 s
  wait. One real miss was found and fixed on the way: a socket seen before the supervisor put its agent in place (t-6088) was cached
  as no-one's for its whole life (`ListenerScan::forget_unowned`). If the script fails again, keep the node log (`AGORA_E2E_LOGS`)
  before widening the wait.
- On gmktec (2026-12-19, t-10930), `apps/web` `src/shell/shellTopBar.test.tsx` (`keeps Tools and the theme after the centred search`)
  once found More holding only Layout, in a cold four-file `vitest run`. It passed in 3 runs of the file alone and in the same
  four-file set again. The demo's previews load lazily (`useDemo`), so the menu may open before they arrive; not checked. Again on
  blackview (2026-12-20, a full vitest with 2 workers under load, b8df5156f + t-11614 slice 2, which touches no top bar code), and
  agent-272's t-11708 gate the same hour: 3/3 alone both times. Wait for the Preview item instead of the test's one `wait(0)`.
- `agora-node` `git::checkpoint_fetch` tests: one failure the fix did not explain (gmktec, 2026-12-19, t-10871 / a25f1f87f). In the
  load proof, 24 copies of the module ran on one CPU with 16 busy loops. After the loaded-deadline seam and the deadline test's
  retry, 1 of 888 tests failed in one round. That round's output was not kept, so the test and the cause are unknown; it may not have
  been the 3 s `Missing`. Five later rounds under the same load showed 0 of 888. If one fails again, keep the panic before calling
  it the deadline.
- Seven tests failed once each in agent-42's first workspace-test pass on gmktec (`e4ce46439`, load 47 to 72 from runaway `ssh-add`) and
  passed alone. Checked on WHITE (agent-134, 2026-12-16), tests only, the test and busy threads pinned to one of 32 cores, 5 runs each:
  - `agora-adapters` `host::tests::a_flood_past_the_start_cap_fails_the_start` (`host.rs:2852`, `took 11 s` against 10 s): reproduced (48
    busy threads: 0 of 5, took 20 to 25 s; alone 5 of 5) and fixed: the start's time limit is 300 s and the bound 200 s, since a start ended
    by the limit is not `StartTooLarge` anyway (after: 5 of 5 under the same load);
  - `agora` `tests/restore_drill.rs:299` (`the restored hub's present took 6478 ms, over the 5 s recovery target`): that 5 s is the
    approved recovery target of `docs/design/backup-restore.md`, measured in the test, so slower than 5 s under load is a finding, not a slip. Measured (agent-249, 2026-12-16): unloaded 0.5 s, with 8 busy processes
    2.4 to 2.8 s, and a starved core goes over the 5 s target. That is a real performance bound, not a test slip, and the target is not
    loosened (the maintainer, 2026-12-16: leave it as it is);
  - `agora` `tests/acp.rs:958` (`cancelling_a_turn_keeps_the_queue_unless_told_to_drop_it`): reproduced on gmktec (agent-59, 2026-12-18:
    8 copies and 16 busy loops pinned to two CPUs, 31 of 48 failed) and fixed in the test. A prompt's waiting mark clears when the
    adapter acknowledges its send, at the supervisor's next tick, so the answer can be in the conversation a tick earlier; the test now
    waits for both (after: 48 of 48 under the same load);
  - `agora` `tests/hub_dial.rs:346` (the shared 20 s `wait`): not reproduced. The whole file under load on gmktec (agent-59, 2026-12-18:
    4 copies and 8 busy loops on two CPUs, one round) never failed there. Under that load three tests failed at an agent start through
    the hub instead: `a_clients_terminal_is_relayed_through_the_hub_with_input_and_close` (its 20 s wait for the start's answer),
    `a_registry_kind_that_fetches_starts_only_when_a_device_signed_its_start` and
    `the_terminal_console_follows_a_chat_agents_conversation_sends_a_request_and_stops_it` (`node.timeout`). The relayed test alone,
    8 copies: 40 of 40 with 4 busy loops, 0 of 40 with 16 (about 107 s a run). A start starved past its deadline far above the canary's
    load; nothing changed. Where a start's time goes (agent-59, 2026-12-19, t-10916: temporary timing prints along the path, client →
    hub → uplink → control socket → `execute` → back, never committed; 8 copies pinned to two CPUs): unloaded a start takes 0.49 s,
    with 4 busy loops 3.8 to 4.1 s (8 of 8), with 16 busy loops 5.9 to 6.3 s (8 of 8 this time, 15 s a round). The hub never takes more
    than 25 ms of it at any load (routing in, writing to the node, the answer back), nor does the uplink. About 90% of it is
    `ControlContext::reload_manifests`, which every `AgentStart` (and `AgentKinds`, `AgentLaunch`, `AgentResume`, `AgentRestart`,
    `AgentPromptLaunch`, `AgentPromptReview`) runs first: it parses all 48 kinds again (registry and built-in) and rebuilds every kind's
    detector under the supervisor lock (`register_loaded`). With 4 loops that is 3.0 s of parsing plus 0.66 s under the lock; with 16,
    4.3 s plus 1.2 s. Git and the spawn take the rest (0.2 to 0.45 s). So the failures were not a starvation in the hub's or the node's
    start path: they came from the debug build's per-start manifest reload, slowed by a starved CPU. In a release build the same reload
    costs 12 ms per start on a free CPU (7.4 ms of parsing, 4.6 ms of detectors under the supervisor lock), against `agora-bench
    pipeline`'s 75 ms start. That is about 16% of a start, and its lock time holds up the supervisor tick and every command behind it.
    No test timeout was widened. The product change is done (t-10929): a start reloads only when the manifests folder or the kept rule
    list changed, and builds the detectors before taking the lock (`docs/design/performance.md`, "A start's manifest reload").
- Three `agora-node` tests failed in one parallel run of the whole lib on WHITE (agent-134, 2026-12-15, tip `8196baa21`: 1808 passed,
  4 failed, the fourth being the checkpoint-fetch test fixed with it), then passed alone (5 of 5 each), under every CPU-only
  load tried (one core, up to 64 busy threads, 5 of 5 each) and in the same lib with `--test-threads=1` (1812 of 1812). Not reproduced under
  CPU load on WHITE; needs I/O, socket or process-start pressure, so no fix from reading the code:
  - `flow_checks::tests::a_check_past_its_limit_is_ended_with_what_it_started` at `flow_checks.rs:997` (`started.elapsed() < 3 s`: the
    check's program runs 3 s and the bound is 3 s, so a slow start or kill fails it);
  - `github::webhook::tests::webhook_queues_a_fifth_delivery_when_four_workers_are_busy` at `webhook.rs:955` (`read_to_string(..)
    .unwrap()` got `ConnectionReset`; unproven: the receiver's 750 ms `HEADER_WINDOW` ran out while the test wrote its five headers);
  - `uplink_client::tests::a_hub_that_goes_silent_is_dropped_after_the_deadline_so_the_node_dials_again` at `uplink_client.rs:5715`
    (`Err(Suspended)`, not `Silent`; unproven: `FAST`'s 250 ms `suspended_after` was reached by a paused thread, as
    `an_idle_hub_that_answers_pings_is_never_dropped` found before and fixed there with its own `Liveness`).
- **Docker visual's `pack-{export,import,keys}-desktop-{dark,light}` are not byte-stable, but never fail** (blackview, agent-205,
  2026-12-08, t-4543, on 7bf84fc75 with current baselines). In three back-to-back `--update` runs, these six shots differed byte
  for byte between runs, and the other 20 never did. Each pair differed by 3–31 pixels, max channel Δ 1–4, and pixelmatch at the
  harness's 0.1 threshold (0.02 from 2026-12-17, which still passes a channel off by 4) counted 0 for every pair, so the compare stays green. The earlier 2231 vs 2237 counts were taken against
  stale baselines. The blur is ruled out: with `backdrop-filter: none` the runs still differed (3–6 pixels, Δ 1). The pixels are
  anti-aliased rounded-corner edges while a dialog is open: the top bar's search box and its Ctrl O chip under the overlay, and the
  theme cards' corners and checked box inside the opaque dialog. Watch for two things. An `--update` run rewrites these six PNGs
  even when nothing changed, so commit only the baselines a change really moved. If a compare ever counts pixels here with no change
  behind them, start from the probe below before any wider threshold. Probed 2026-12-19 (agent-1, t-10851's session, Mac Docker on
  arm64, 3 `--update` runs per variant, sha256 of the six PNGs; blackview not run, so the other 20 baselines are unchecked with the
  flag): the same six differ there. A dialog snapped to whole pixels (no half-pixel `translate(-50%)`), no dialog shadow, and
  transitions and animations off all stay unstable. An opaque overlay (the dialog's own pixels unchanged) makes all six byte-identical,
  so the variation is the page under the translucent `.kit-overlay` (70 % `surface-0` with `backdrop-blur-sm`) when composited. Of the
  Chromium flags, `--disable-partial-raster` alone (in `chromium.launch` args of `scripts/visual-regression.mjs`) makes all six
  byte-identical in 3 runs; `--num-raster-threads=1`, `--disable-gpu-rasterization`, lcd text and Skia runtime opts alone do not. Left
  as is (leader, 2026-12-18): the compare counts 0 pixels. If it ever matters: add that one flag, then Docker-visual on blackview and
  check that all 26 stay at 0 px before committing it.
- `scripts/e2e-team-chat-reload.mjs` failed once in agent-113's local-ci at dcf76d723 (blackview, 2026-12-07). The run used a
  clean clone with its own target, with other cargo runs going beside it. The error was "no relay socket for agent-1" after
  `relaySocket`'s 15 s wait: the fake agent's relay never listened. A fresh rerun on dcc3e76a2 passed 8/8, and CI's web job
  passed it on 34827b88c. Not reproduced. If it shows again, print the fake agent's stderr and the node log for agent-1 before
  widening the wait.
- **CI's "The same pane moves under WebKit (t-3078)"** (`E2E_ENGINE=webkit node scripts/e2e-pane-move.mjs`): run 47679689550 on
  e23df23bc failed in `startStack`'s login, "page.waitForSelector: Timeout 10000ms exceeded" for "Start an agent", after only the
  page's `interactive-widget` notice. The step passed in all 5 runs before it since it was added (the last on bf13e0577), and no
  login or first-screen change lies between them. Not reproduced on blackview (t-3523; Playwright 1.64.0 and webkit-2370 as in CI, in
  a container): 18/18 runs pass, the window shows 145–169 ms after submitting, 412–511 ms with one CPU, 198–273 ms with two, also
  right after the WebKit plugin-sandbox step as in CI. A stall, not a slow first load, so the wait was not raised: the harness now
  fails with how long it waited, the page's address, whether the hub and node still run, the requests that failed and the page's
  text. Read that on the next red run.
  The next red came in CI run 47718007661 on 6e87c908f (2026-12-07): "no "Start an agent" 10004 ms after submitting … at /; hub running,
  node running; failed requests: none". The page still showed the sign-in form ("Sign in to your Agora … agora hub login … Code Sign
  in"), so the window never left sign-in after the code was submitted, and no request failed. The next step is to find whether the
  submit reached the hub. On a timeout, the harness should also print the sign-in request's status and the code field's value.
  81978e09a added those (the code typed, the form's submit events, POST /api/session's count and answer). The Mac (agent-67,
  2026-12-07, fda4366a4, Playwright 1.65.1 with webkit-2388, macOS's own WebKit) did not reproduce it in 38 runs: 15/15 idle
  (8.0–8.1 s), 15/15 with all 10 cores busy (load ~16), and 8/8 in CI's order (the plugin sandbox under WebKit, then the pane moves)
  with 40 busy loops (load ~50). CI's is Linux WebKit (1.64.0, webkit-2370), so a Linux-only stall may never show on a Mac. Read the
  next red by the two ways the window stays on the form with no failed request: `SignInCard` sends POST /api/session only when its
  React state `code.trim()` is set, and `signIn()` is a bare `fetch`. "POST sent 1x, answered no answer" means the request stalled in
  WebKit's network stack. "submit events 1, POST sent 0x" with a code typed means the form's state was empty at submit: a remount or
  the fill racing React's handler. Printing the field's value again after the timeout would tell those two apart (suggested to
  agent-192's harness port).
  CI runs 48140582386 (463abbdfd) and 48147149952 (5746e90b6), back to back on 2026-12-08, failed here with `code typed: "", submit
  events: 1, POST /api/session sent 0x`: the field was read back empty straight after `page.fill`, so a render took the value and the
  form submitted nothing (the second branch). Not reproduced on blackview (8/8 under WebKit 2388). `startStack` now fills the code
  again until the field holds it 100 ms after a fill (up to 20 fills) and prints `the code field lost the code Nx` when it had to
  (t-4513). Remove this item after CI's WebKit steps pass a few runs; if the refill line shows, find what re-renders the sign-in form.
  (t-10669: the Mac's 60 s `waitForSelector` stalls under load in this script were not this sign-in: the first layout was written to
  localStorage directly and the page's own 200 ms save overwrote it before the reload; fixed in 5c649d2a1.)
- **`agora-node`'s `git::tests::a_checkpoint_is_reachable_only_with_every_commit_and_its_branch`** (WHITE, 2026-12-06, t-3387's
  full `cargo test -p agora-node`): it failed once at `git.rs:5152` (the `checkpoint_reach(...).expect("reach")` of the test's own
  repository); it passed alone right after. Probably a `git` child that was slow under the full run's load (Windows). Fix with a
  proof if it shows again: print the error `checkpoint_reach` returned.
- WHITE only, in a full parallel run (t-2154, 2026-12-05): in `cargo test -p agora-hub -p agora-node -p agora`,
  `start_attach_stop_from_the_command_line` (`crates/agora/tests/cli.rs`) lost the first letter of its typed `stty size` (the shell ran
  `tty size`). It passes alone, 3 of 3. It looks like timing under load (a key sent before the shell reads input), not a code change;
  fix with a proof if it shows on another machine or in CI.
- `crates/agora-node/tests/agent_spawn.rs:1538` `a_helper_acts_without_asking_only_when_the_signed_decision_names_it`: the signed
  decision's resolve answered `protocol.invalid_message {field: approval_id}` (the request had left the queue) once in a full local
  `cargo test -p agora-node` on blackview (2026-12-04, 2a27afea4's tree, 4 test threads); 3 of 3 alone, the file 21/21, the next full
  run green. Mechanism proven (agora-86, by injection: the parent probe killed after the refused signatures gives exactly this, with
  `AgentExited` then `ApprovalResolved {approved: false}` then a new `AgentStarted`): the parent exits, so its waiting start is withdrawn
  (ADR-0057, `daemon/node.rs`, a crash the supervisor restarts included), so the decision finds no request and is refused; product as
  built. Why the parent exited is still open; not reproduced in 63 runs (loaded whole file, 8 single runs in parallel). On a failed
  decision the test now prints the node's events for the request and the parent (its exit code, a restart) and what still waits. The
  named candidate is fixed (t-3688): the fake probe ended with success on a byte of its input that is not UTF-8 (`read_line` into a
  `String`), and now reads its input as bytes (`agora-fake-agent` `tests/cli.rs`
  `the_probe_stays_up_on_input_that_is_not_utf8`, red before the fix). Nothing in this test is known to type such a byte to the
  parent, so the flake's cause is not proven: if it fails again, the exit code it prints says whether the probe still ended on its own
  (0: the end of its input or a read error) or was ended.
- `crates/agora/tests/front_door.rs:1356` `a_stop_that_reaches_the_node_twice_at_once_still_stops_it_cleanly` (blackview,
  2026-12-05, agent-113): failed once in a `cargo test --workspace` run beside the local-ci browser steps (machine loaded, about
  1 GB free memory), on 471f726f8 plus t-2305; 3 of 3 alone, and the full local-ci workspace run on 789db3b82 passed it. Cause
  unknown; rerun it under load (many threads, a concurrent browser) to find the race before changing it. Tried on gmktec (agent-42,
  2026-12-15, t-7286, main of that day): 150 of 150 runs passed, six at a time beside 12 CPU-bound processes (load 12 to 18 on
  12 cores), 3.5 s alone. Not reproduced, so no fix; the memory-starved case (about 1 GB free) was not tried.
- `crates/agora/tests/helper_signin.rs` `a_sign_in_on_the_agents_terminal_reaches_nothing_agora_keeps` (blackview, 2026-12-02,
  t-805): the first combined Cargo run stopped at `Running tests/helper_signin.rs` / `running 1 test`, with shell exit status
  `143` and no assertion or test result. The isolated retry passed in 21.94 s and the next CLI suite reached a pass for this test
  in 17.01 s. The source of the interruption is unknown.

- `crates/agora-node/tests/agent_spawn.rs:639` `a_decision_as_the_request_is_made_finds_it_and_frees_the_caller`: "the start did not
  reach the approval queue: Timeout" (its 30 s wait on `pause_next_filing`) once on Ubuntu CI (run on 0fbbe5ab, a test-only change in
  the agora crate). Not the decision's slot release (the test reads the reply only after the decision returned; a 3 s pause after
  the outcome in `Spawner::decided` still passes). The test now says which start, whether the parent still runs and what the call
  answered; read that on the next red run.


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
  2026-12-06 (t-3357, white/agent-85): not reproduced on WHITE under load (120 runs of the test alone, 8 at once, plus 30 runs of the
  whole suite, 3 suites at once, while browser runs went on), with the same "could not leave the job" path as CI. The suite's other
  failures in those runs came from running suites side by side: `free_port` handed two suites the same port, so a front door met
  the other suite's hub (`BadSignature`) or a hub never started (no `ca.pem`); one suite at a time, as CI runs it, cannot do that. Most
  likely left: the supervisor giving up on the front door's handover (`supervise-handoff-lost` in `node.log`, 5 s `HANDOFF`) on a slow
  runner. Still: read `node.log` on the next sighting first.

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
  (6f40e075b, 343d16c62, the second being `agent_spawn.rs` `a_decision_handled_as_the_node_stops_starts_no_helper`). One cause is
  found and fixed (t-3936): the scope was named by the agent id and the start's nanosecond only, so two nodes or supervisors in one
  test process starting an agent of one id at once got one unit name, and systemd-run refused the second ("already loaded"). Seen in
  `control::bound_prompt`'s fixture, 1 in 6 runs at 8 threads, none in 12 after the fix. If a start still fails at once with the
  unique name, print systemd-run's error before anything else; a retry without systemd-run stays a fallback idea. Also seen once
  beside a second cargo run (agent-191, 2026-12-07, 3/3 alone): `workspace_node.rs` line 214, the first `by_hand` check that both
  worktrees are kept in use; its tests' nodes give their agents the same ids, so the fix may cover it. Not reproduced; the panic
  line was not kept.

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

- **Two soft-wrap gaps the repaint keeps** (ADR-0100 Amendment A, accepted there with no fix planned; t-5171 fixed the wraps within
  the screen). A wrap at the kind 4/live boundary: the replay in `crates/agora-node/src/history.rs` ends without it (at 10x5,
  `hard line\r\n0123456789abcdefghijABCDEFGHIJklmnopqrstKLMNOPQRSTend` leaves `0123456789` apart when widened to 20, where the node
  joins it to `abcdefghij`). And xterm.js against Alacritty at scroll margins (margins 1-3 on five rows, `0123456789X` from row 5
  column 1: Alacritty wraps row 5 with no next row, Chromium's xterm marks row 5 a continuation of 4).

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
- `key→echo` p95 is still ~70 ms under 16 flooding panes, far over budget (`t-5963`, 2026-12-11, `a116b7de3`: `perf-panes.mjs 16` 3-run
  medians `key->echo` p50 30.1 / p95 71.0 ms); next suspect: client-side xterm write/DOM draw under flood (`back->drawn` p50 19.1 /
  p95 53.9 ms) and hub/relay-to-window frame queuing (`out->back` p50 1.9 / p95 31.9 ms). `t-6285` (2026-12-11) tested `WebglAddon`
  on Mac Apple M4 (`key->echo` `29.2/39.3 -> 29.0/39.5 ms`), `batch-raf` (`27.7/66.2 -> 34.5/79.1 ms`), and checked inactive tabs
  (`Workspace.tsx` already unmounts `!visible` tabs); DOM default kept, leaving xterm.js synchronous parse/layout or `out->back`
  queuing as the remaining bottlenecks.
- Phone touch targets under 44 px, found by the visual pass's audit (t-6672, 2026-12-13, demo data): the Terminal / Conversation switch on an agent's
  screen is 38 px high, the four frame-colour dots on a Machines card are 16 × 16, "Leave safe mode" is 16 px high and a Settings "Off" button is
  39 px wide. Each is a layout decision for its screen; remove the line when the last is fixed. Re-run `scripts/screenshots-visual-pass.mjs --audit`.
- The visual-pass script (`scripts/screenshots-visual-pass.mjs`) cannot yet take the Theme editor and import or the plugin panel on a desktop: their entries
  open the old layout's panes, and the shell reaches Theme and plugins another way (t-6672, 2026-12-13). Find that way, update the three entries
  (`theme-editor`, `theme-import`, `plugin-panel`), and remove this line; the phone's Theme shots already work.
- The terminal client's layouts have not been read against the UI vocabulary or in Turkish (t-6672; its text has): run
  `cargo run -p agora-tui --example app_demo` on mac or WHITE, in English and with `AGORA_LANG=tr`, read every screen, remove this line.
- **Hub fencing group (F2779, F2799, F2800), prepared, not pushed.** Proofs are graded in [the plan](../reviews/2026-12-13-fencing-takeover-drill-plan.md): 14a (a record's sole CA block, the superseded cache) is red/green proven; 14b (a fenced hub refuses enrollment, pairing, node queries; previous-CA expiry on an open connection) has one red-proven part and five parts that need red tests first. It waits for the takeover drill (t-6638) and goes in the next release with it; the diffs are in the pile hand-over.
- **`credentials` tests failed once in a Codex agent's full-workspace run on gmktec** (2026-12-13; agora-node `a_grant_that_reaches_the_secrets_folder_refuses_the_start` and `..._adapter_start_and_resume`, c6a147357). Not reproducible from a normal shell, through cargo, under load or with the workspace's unified features; a grant spelled through a link is refused (9c336fdca); CI's Ubuntu is green. Suspect: the agent's own sandbox around the test process. If it shows again, run the test from a shell that is not an agent, or under `strace -f -e trace=landlock_create_ruleset,landlock_restrict_self`; remove this line then (details: `docs/reviews/2026-12-13-review-card-evidence.md`).
- **A repository literally named `repo.git` folds into `repo`** (ADR-0115, 2026-12-15; suspected, no reported case). `fold_project_id` strips a lowercase `.git` as the transport suffix, so `owner/repo.git.git` and `owner/repo` become one project id. A fix that kept the literal name was pushed (366764f5c) and taken back: the web's fold, the TUI's board test and ADR-0115 all say a `.git` spelling names the same project, so the fix has to change the Rust and TypeScript folds and their tests together, with the ADR's wording.
- **A paused or wedged hub is never taken over automatically** (t-6793 A5, 2026-12-14; proven, a decision for the maintainer). The standbys' probe of the old hub's addresses (`takeovercmd::probe`) is a TCP connect, which a SIGSTOPped (or deadlocked) process's kernel still completes, so both standbys log `old_hub_answers`, never ask for a vote, and no one takes over; the woken hub stays the hub (one hub, no split brain). The plan's A5 expected a takeover while it is paused. `a5_a_paused_hub_is_not_taken_over_because_its_kernel_still_answers` in `takeover_auto_drill.rs` pins what happens (A1, a killed hub, is the control: laptop takes over in 11.6 s). Decide: keep (the probe stays a connection; a wedged hub is the person's to restart), or make the probe need an answer (a TLS handshake that completes within a second) so a wedged hub counts as lost. Either way, change the test and the plan's A5 line in the same commit, and remove this line. A2 (a hub cut from its standbys) is still unbuilt: it needs a seam for the hub's lease clock and a root-free way to cut one process from the others.
- **`Hub::step_down` checks the epoch outside the lock it then writes under** (t-6961 14b, 2026-12-14; suspected, no deterministic proof). `step_down` reads `superseded()` for "already down for this epoch or a higher one", then verifies the record and writes `SUPERSEDED_KEY` and the cache as separate steps, so two step-downs for different epochs running together could leave the lower epoch stored last. Sequential calls are guarded (`a_hub_steps_down_only_on_the_owners_record_of_a_higher_epoch`); a concurrent one needs a hook between the check and the write to show, which the code has not got. If it ever shows (a hub that stepped down for epoch 2 after epoch 3), take the cache lock across the check and both writes and add a test with that hook; remove this line then.
- **A browser's DevTools View is by design for `--remote-allow-origins=*` only; View opens the browser's own page** (ADR-0196 D3, t-11594, the leader, 2026-12-20; not built, not planned): the `Origin` a forward carries is the preview's, with a port assigned when the person opens it (or the app's loopback mirror), so no program can list it when it starts its browser, and an exact origin never matches in practice. A port the node found for `--remote-debugging-port=0` is the one listener of the browser's own process; if it were a wrong service, View opens that service's page, which the person sees. Reopen only if a real case shows otherwise.
- **Fix the `allow_origins` comment in `schema/agora/v1/open_url.proto`** (ADR-0196 D3, t-11594): it says a window offers View "for `*` or its own origin"; View is for `*` only now. A comment only, but the schema directory needs the maintainer's OK: do it with the next schema step.
- **Windows confinement fails under a folder whose ACLs give the user no WRITE_OWNER** (t-11636, found on WHITE, 2026-12-21). The
  confinement labels the agent's folders Low, which needs WRITE_OWNER on each. WHITE's `D:\Codebox` tree carries explicit ACLs (a
  `CodexSandboxUsers` group, the user reaching it only through `Authenticated Users:(M)`), so `Confinement::new` fails there with
  `LabelFailed` (PermissionDenied), for the node's own start and the kept one alike; the same tree copied to `%TEMP%` confines fine.
  Wanted: `agora doctor` names the missing right and the folder, and the refusal the window shows says which folder. No change to
  WHITE's ACLs (the leader).
