# Follow-ups (from 2026-11-26)

Small leftovers, suspected bugs and flakes that used to be GitHub issues. From 2026-11-26 the repository keeps no open issues or pull
requests: work lands on `main`, and what is left is listed here or in the [roadmap](roadmap.md). An item is removed in the commit that
fixes it; one that needs a decision says **decision**, one that needs another machine says **win** or **mac**.

Sources: #1150 (the low-priority list from the 2026-11-23 reviews onward), #1125 and #895, all closed with a link here.

## Bugs and design gaps

- **The gallery scrolls sideways at 300 px** (web, `e2e-chat-touch` "at 300 px with a mouse the gallery page has no sideways scroll";
  7 px on Linux Chromium, 6 px on the Mac). Cause, measured on Linux: in `StartApproval.tsx` the cross-machine grant's
  `[data-remote-scope]` block sits in a `flex-col items-start` parent 144 px wide, so it takes its min-content width, and the
  `kit-seg` item "Until its run ends" is `truncate` (nowrap), so that min-content is 209 px and the block grows to 215 px (its
  `max-w-full` follows the block, not the parent). Adding `self-stretch` to the `[data-remote-scope]` div bounds it by the parent; the
  segmented control then wraps or truncates in place (checked: the page no longer scrolls at 300 px).

- **`e2e-chat-touch` "button session.rs: covered by Jump to latest" on the Mac** (test-only, intermittent: 1 of 5 runs on macOS Chrome
  158; Linux and WHITE pass). mac/agent-40 caught it: `elementFromPoint` at the chip returns the `<path>` of the chat's own
  `.terminal-jump` pill, which `measure()` had already set to `visibility: hidden`; Mac Chrome sometimes still hit-tests that hidden
  button's SVG child. Nothing to change in the UI (the pill floats there by design); in `measure()` hide it with `display: none` (or
  ignore hits inside `.terminal-jump`).

- **`e2e-helper-rows` fails 6 checks on Linux, already before e16aa1f7**, so not the rename pencil: at 200 px a helper row shows
  54/105 px (rose) and 58/105 px (sky) of its name in a 150/162 px row (100 % and 125 % text), and at 272 px with large text a row's
  focus opens no tooltip. Not looked into yet.

- **Board handoffs and members** (**decision**, narrowed): a member now gets the hub board's `HandoffCreated` and `MessagePosted`
  (stamped `producer_id: "hub"`, hub-wide agent keys) when the sender is theirs, and for a handoff when both ends are, as the node's
  copies already did (ADR-0103's both-ends rule, applied to the hub's keys the way leases were). The maintainer may still narrow it:
  `HandoffCreated.summary` is shared-board task text, and a member otherwise sees no board (`TaskChanged` stays hidden).

- A terminal agent taken up from the holder and later restarted (its process ended) runs with no confined identity: the take-up
  registers its mesh endpoint with none (the held process has none to match), and the restart keeps that. Where confinement is keyed
  on an identity (a Windows AppContainer), the restarted process would then start unconfined, and its endpoint admits any process of
  the user. This was so before the take-up kept the agent's mesh flags (2026-11-29); check it on Windows, and give the restart a new
  identity with a re-registered endpoint if it holds.

- **ADR-0118: a confined agent's hooks file on macOS and Windows.** On Linux a confined agent gets its hooks file read only (decision 8).
  macOS: the Seatbelt profile closes the node's folders after every grant and `build_profile` leaves out a read that resolves below
  them (only the generated Git config is reopened); reopen the exact file there after measuring it on a Mac, then set
  `NODE_FILE_GRANT_WHEN_CONFINED`. Windows: no hooks file until decision 9's check of how the tool runs a command hook.
- **Refuse write grants below the node's data folder** (agora-ac's review of the confined hooks file, T86): `first_protected_reachable`
  refuses only a grant at or above a protected path, so an owner `sandbox.write` entry inside `<data>` (say `<data>/hooks`) passes and
  would let a confined agent rewrite other agents' hooks files. Refuse write grants at or below the data folder while still allowing
  read grants below it; it also closes part of the #1146 residual. Check first that no legitimate write grant lies there.
- **Suspected, macOS: confined agents may not read the node's files they are given** (found while placing the hooks file, not measured):
  `build_profile`'s `resolve` drops a read entry that resolves below a denied folder, and the node's home is denied. The shared
  servers' file (`<data>/shared-items/agents/<agent>.json`), the shared skills folder and a directory agent's `.sessions` config would
  then be unreadable to a confined agent on a Mac. Asked of the Mac session: one confined start with a shared server.
- **ADR-0118 step 4/5 (**human**): Claude Code's and Codex's hooks.** The writer, `flag` and the end-to-end path are built and tested with the fake agent; the shipped Claude Code manifest gets `[hooks]` only after a check on a real version (decision 9: events, stdin shape, `permission_prompt` matcher, and how it runs a hook command on Windows, whose quoting is POSIX today; no hooks file is written on Windows until then,
`agora_platform::HOOK_COMMANDS_POSIX`). Codex waits on its own check.
- **Merged boards and the stored position** (review of the restored board's first sync, 2026-11-29): a board merged from an older hub's
  per-spelling boards (ADR-0115) takes the first part's stored position, so a lease from a later part stored at a later position,
  held by a run that began between the two, is taken for a new run and given back (a false positive; older hubs rarely stored a
  position). A position per lease would settle it.
- **Agent names on every device (decision).** A name given from the agent list (`apps/web/src/net/agentNames.ts`) is kept in that
  browser only. Keeping it the same on the phone and other browsers needs a second `UserSettings` key (the hub's key set is closed to
  `themes`, `settings.proto`), which is a schema change for the maintainer; showing it in the terminal client and to other agents
  would need the hub to keep it. The value already carries a time per name so two devices can be merged.
- **ADR-0130 channel notices, the rest** (the hub and the owner's window are built): members' reads with access checked per page wait
  on members seeing the shared board at all (a scoped view holds no board today: its own decision); agents' reads through the board
  and the dispatcher half (decisions 2 and 3) need their exact messages approved first; a channel offered from older Team chat than the
  window's last 50 messages.
- **Machine figures, the rest** (ADR-0136): the phone's view of a machine's figures and of disks running low, and ADR-0064's clean-up
  buttons in the window. On a Mac, `/` and `/System/Volumes/Data` share one APFS container and report the same free space, so one disk
  running low shows twice; decide whether the card or Needs you folds them.
- **Shared MCP servers at a URL whose headers need a secret** (ADR-0122 Amendment A point 4): still refused (`secret_needs_launcher`);
  the launcher could become a small stdio-to-HTTP bridge that adds the headers. Also a `share.launch` audit row on the node.
- **Shared items of a take-up without a ledger entry** (review of the crash-restart prune): a run taken up from the holder whose ledger
  entry is gone gets no started-with list back, so its first restart prunes nothing: items revoked since stay in its kept servers'
  file and skills folder (as before the prune). Rare (the ledger keeps every running agent); fix by pruning the kept file against
  today's items when no list is known.
- **Shared server launcher, residuals** (review of 36ded6a8): a launcher killed outright takes its server with it on Linux
  (`agora_platform::end_with_parent`, `PR_SET_PDEATHSIG`), but not what the server started (`npx`'s child, in its group) and not on
  macOS (no parent-death signal there): those run until their input closes. The group kill after the server was reaped could in
  theory hit a reused group id in that instant (signal before reaping, `wait_unreaped`).
- **Shared MCP servers for Codex and WrongStack** (ADR-0122 step 3b): Codex takes MCP servers only as `-c mcp_servers.NAME...` overrides,
  which would put a filled secret on its command line (readable by other processes of the machine); find a way that keeps secrets off
  the command line (its config file under a node-owned `CODEX_HOME` overlay, or an env var it reads) and check it on a real version
  before its manifest gets a `shared_flag`. WrongStack's `--mcp-config` has not been checked for a second file either.
- **Hub CA for browsers, if ever** (narrowed after the guides steer people away from trusting the CA, T85): name constraints on the
  hub's CA itself would cut machines off when the leaf's names move, so it stays unconstrained. A second, browser-only CA constrained
  to the names of the moment (re-made when they change) is the shape that would fit; build it only if people keep asking to drop the
  warning without Tailscale.
- **Durable node handoff writes**: the node writes, syncs and prunes records while it holds the broker mutex. Measure worst-case contention before moving I/O out of the lock.
- **Confinement on Linux, residuals of #1146:** a grant that leads below a closed path (anything inside the node's data folder) passes
  both checks (no no-follow walk like macOS's #545); where `/home` links into `/var` (Fedora Atomic), the default `/var` read grant holds
  the node's folder and every confined start is refused (needs a design: leave the home folder out of that grant).
- **Fleet answer** (F182x, suspected, narrowed): two clones differing only in case on one older node get commands in the latest
  clone's spelling. (An offline machine's last `agents_running` beside no listed agents is the spec, now said in mesh-tools.md; a
  `Repo.GIT` remote folds on the case-insensitive hosts, ADR-0115, and stays exact elsewhere by design.)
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
  WebView2 on Windows, WebKitGTK on Linux), not only in Playwright's builds (agora-ac's review of 7b0292c4).

- Holder link v1/v2 on Unix (ADR-0137 decision 3): a v3 node still takes an older holder, until the release that drops the fallback.
  Holders can live for a long time: mac's holder from the 0.3.40 era is still running (agora-ac, 2026-11-28). After the drop, the node
  refuses such a holder, and its agents are lost. No path moves running agents from an old holder to a new one. So the release that drops
  v1/v2 needs both:
  - a release note that says plainly the agents end: at a quiet moment before updating, `agora down --agents` stops them and the old
    holder. After `agora` starts the new holder, they resume from their sessions where the kind can resume. It is not lossless;
  - a `doctor` check that names a running holder older than v3.

## Windows (**win**)

- **Shared skill file names Windows reserves** (ADR-0122 step 5): `valid_skill_path` allows a part like `nul` or `con.md`; on a Windows
  node writing it fails, so that machine's agents start without the scope's skills (said once as `skill_not_written`). Decide whether
  the shared rules refuse such parts (hub, node and window together) so the owner hears it at publish time.
- **Node.js agents cannot spawn when confined** (was #895; ADR-0105). Cause in libuv's `src/win/pipe.c` (the server end of the stdio pipe
  is created with NULL security attributes). Filed upstream as libuv/libuv#5464 with a fix proposed in libuv/libuv#5467. Done when a
  Node.js release carrying the fix is verified confined on Windows (ADR-0105 decision 4); until then the docs say Node-based agents do not
  work confined on Windows.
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
- **Performance budgets missed on Windows 11** (ADR-0022, tracked, not relaxed): node cold start 2 760 ms cold / 197 ms warm against
  200 ms (mostly serial `git.exe` spawns; the side-by-side identity queries are merged, not measured on Windows yet); keystroke → echo p95
  18.21 / 17.45 ms against 16 ms (likely the ~15.6 ms timer tick in ConPTY, not measured alone).

## Previews (ADR-0088)

- The hub relay carries `Origin` unchanged and rewrites `Host` to `localhost:<port>` (the maintainer, ADR-0088 Amendment A point 8).
  A TLS-terminating reverse proxy on the loopback in front of a hub is not recognised by the node's probe (it shows its own
  certificate); the per-port deny list below would cover it.
- The owner's policy naming ports below 1024 that may be forwarded, and a per-port deny list (decision 3 says "unless the owner names
  them in policy"; today every port below 1024 is refused and nothing else can be denied by policy).
- If members ever get preview commands (today `command_allowed` refuses every `Preview*` command to a member), the node's
  `PreviewList` and `PreviewClose { all }` must filter by the signing device: their answers name every forward (review of 7f16c518).
- A local client that reads its control connection slowly still holds that connection's other streams while a preview send waits; the
  hub link avoids it with a local connection per preview connection.
- **Hub step 3, left:** the audit row `preview.enter` names the person, the machine and the outcome but not the forward and its port
  (the audit table has no column for them; a store migration); `PreviewSuggested` reaches the owner but not yet the person who started
  the agent (point 7); the keystroke round trip under a preview was measured on
  loopback only (`crates/agora-hub/tests/preview_priority.rs`: p95 2.8 ms at 1.9 GB/s toward the node); over a slow link the kernel's
  send buffer can still hold preview bytes ahead of a command (bounded by the credit windows): measure on a real remote node and, if
  needed, cap the link's send buffer or pace preview frames.
- The default budgets are "no limit" for the rate and the forward's total (only the chunk, the window and the connection caps hold):
  choose real defaults once previews run against real dev servers.

## OS shutdown notices (**decision**)

- A logind delay lock on Linux (`Inhibit("shutdown:sleep", …, "delay")` with `PrepareForShutdown`) and a macOS power-off notice, so the
  node writes its state before anything is signalled. Linux needs D-Bus.

## Flaky tests (fix with a proof)

- `crates/agora/tests/hold_node.rs` `a_reattached_idle_agent_is_idle_not_unknown_even_when_its_screen_says_nothing`: "timed out waiting
  for the idle state" (the 20 s `wait_for`) once on Windows CI (run on 1aa60f2e, a test-only change to another test), after passing on
  the four Windows runs before it. Its agent is a PowerShell one-liner; a slow PowerShell start on a loaded runner is the likely cause.
  It failed before any node restart; 5 of 5 alone on WHITE (3 s each), the other 15 hold_node tests passed in that run. The failure
  now prints the state and the screen (dd5e0ef8); read them before widening the wait.

- `apps/web` e2e "The same plugin sandbox checks under WebKit": `a plugin taking the focus while not in use cannot keep it` failed once
  on CI run 46261157676 (88840a0c, a node-only commit): `stopped: ""; frames left 1`. Not looked into yet. Again on run 46306576945
  (97e05651, a test-only commit), the same words.

- `crates/agora-node/tests/skip_approval.rs:1265` `a_queued_prompt_waits_for_a_mode_reported_just_after_the_turn_ends` failed once on
  macOS CI (run 46304996382 on 2dcb1269, a docs-only commit); 27 others in the file passed. Not looked into yet.

- Two in 1 full local `cargo test -p agora` run on blackview (2026-11-29, load average about 7; right after `npm run build` in
  `apps/web`), each passing alone after: `tests/self_report.rs:103` (both hook-report tests: agent-1 did not reach the wanted state
  within the 40 s wait) and `tests/plugin_kit.rs:167` `new_makes_a_plugin_that_packs_and_passes_and_never_overwrites` (a scaffold file
  differed from `apps/web/plugins/starter`; the web build runs `tsc -p plugins` over that folder, so check whether it rewrites a starter
  file the binary embeds).

- CI run 46218523033 on 2ad100e4 (a TUI-only commit), each once: `agora-hub` `preview_net::tests::a_preview_goes_through_its_own_origin_with_only_its_own_cookies`
  on Windows (preview_net.rs:941, `enter` refused `preview.unavailable` reason `no_origin`), and `agora-node` `tests/agent_spawn.rs`
  `a_helper_acts_without_asking_only_when_the_signed_decision_names_it` on Ubuntu (line 1450: `agent.not_found` where
  `agent.option_invalid` was expected, the first `agent_start` right after the parent's launch; the same family as the
  `agent.not_found` races below).

- `apps/web/src/themes/sync.test.ts` "carries packs to another device, where nothing of them is applied until picked": failed once on
  CI (run 46215902890 on 9a7d2a33, a TUI-only commit; line 348, device a still listed the pack after b forgot it and a read again),
  5 of 5 locally. Its sibling with a frozen clock passes, so look at the order of b's forget write and a's refresh with a real clock.
  The shared checkout has uncommitted work in `themes/sync.ts`: leave the fix to whoever owns that.

- `hub_streams::a_negotiated_handoff_returns_one_receipt_and_rejects_a_different_run` (tests/hub_streams.rs:725, `handoffs_in(&n, ..) ==
  1`): 1 in 1 full `agora-node` run on blackview on 2026-11-29 (the shared checkout's eighth audit batch, which does not touch handoffs),
  3 of 3 alone; the count is read once, likely before a late write lands under load.

- `crates/agora/tests/hub_link.rs` `a_resync_keeps_a_running_agents_shared_board_work` failed once on Ubuntu CI (c88b1564: a `lease_acquire` for `alpha/agent-1` answered `agent.not_found` right after the links came up), passes locally 3/3; and `crates/agora-node/tests/agent_spawn.rs` `a_decision_handled_as_the_node_stops_starts_no_helper` failed once on Ubuntu CI (b6305592). Both look like a race between a link coming up and the hub knowing the node's agents; reproduce under load before changing either. The same answer came again in the shared scene of `board_calls_during_a_resync_never_free_a_running_agents_work` (tests/hub_link.rs:532, `lease_acquire` for `alpha/agent-2`, CI run 46215902890 on 9a7d2a33, a TUI-only commit; again, the same line, in CI run 46251759674 on df96be61, a test-only commit), 0 of
40 alone on blackview; the node records `AgentStarted` before it answers the start, so look at the resync snapshot under the 16 KiB event cap next.

- `crates/agora/tests/hub_dial.rs` `a_clients_terminal_is_relayed_through_the_hub_with_input_and_close`: 1 in 1 full
  `agora-platform` + `agora-node` + `agora` run on WHITE (Windows, 2026-11-28, 19094f5d + the M2.6 Hello/watch fix, 6 jobs), then 3 of
  3 alone and the whole file 37/37. Not looked into yet.

- `crates/agora-node/tests/detection_gate.rs` `a_flickering_screen_is_said_idle_once_under_the_gate`: 1 in 2 full `agora-platform` +
  `agora-node` + `agora` runs on WHITE (Windows, 2026-11-28, the M2.6 link version 3 branch, 6 jobs; 11.4 s against 7.8 s alone), then 3 of
  3 alone and passing in the next full run. Not looked into yet.

- `scripts/e2e-layout.mjs` (not run by CI) is behind the window (found on WHITE 2026-11-29, the same on 8e3e436f): it waits for 4 tabs
  after starting four Shell agents, but the window now also opens the Fleet panel as a tab of that pane (`tab-p1`, ADR-0129), so it
  times out at its first wait; the 2 x 2 preset then holds the Fleet panel and three terminals, and every later step counts four
  terminals. Which panes a preset fills when the Fleet panel is among the tabs is the layout's call; the script follows it.

- `crates/agora-tui/tests/history_replay.rs:166` `a_fresh_pane_holds_the_replayed_history_and_a_resize_refeed_does_not_repeat_it`: once on
  CI macos (run 46143422617, ea6982e5, a web-only commit; 6e01c433's macos passed): after the resize to 60x7 the screen still lacked
  "probe redrawn" (the redraw had not arrived when it was read). Prove whether the test reads before the refeed lands before widening
  any wait.

- `panelcmd::tests::closing_the_panel_closes_the_port_and_the_next_run_gets_the_same_one` (panelcmd.rs:421): once on CI ubuntu
  (job 140634782042, d8b51d03), never alone; likely another test takes the freed port, as the exclusive-bind one below.

- `preview::a_connection_carries_bytes_both_ways_unchanged_and_reaches_only_its_port` (tests/preview.rs:570, `accepted == probed + 1`):
  failed once in CI on ubuntu-latest at a7cb134f (reported by the Windows session, 2026-11-27); later runs on main passed. The count of
  connections the echo server accepted likely races the node's port probe (a probe that lands after `probed` was read). The same run's
  `web` job failed at "Install Chromium" (infrastructure).

- `preview::one_connection_over_the_cap_is_answered_then_ended_with_budget` (tests/preview.rs:684): the program observed 33
  connections against a cap of 32 once on Linux on 2026-11-27. The isolated retry and a second node integration run passed.

- `mesh_bridge::while_disconnected_a_batch_gets_a_batch_of_errors_and_notifications_get_nothing` ("an array", 1 in 350 at 12 threads).
- `mesh_bridge::the_bridge_ends_when_the_clients_output_is_gone` ("the bridge lingers", 1 in 350).
- `hubcli::store_tests::overlapping_saves_never_mix_two_enrollments` (hubcli.rs:2292, 1 in 40 suite runs).
- Windows `control.rs` timing: one more test seen on 0.3.40's main runs, name not recorded (the stuck-write test's 5 s budget is
  now 20 s).
