# Follow-ups (from 2026-11-26)

Small leftovers, suspected bugs and flakes that used to be GitHub issues. From 2026-11-26 the repository keeps no open issues or pull
requests: work lands on `main`, and what is left is listed here or in the [roadmap](roadmap.md). An item is removed in the commit that
fixes it; one that needs a decision says **decision**, one that needs another machine says **win** or **mac**.

Sources: #1150 (the low-priority list from the 2026-11-23 reviews onward), #1125 and #895, all closed with a link here.

## Bugs and design gaps

- A terminal agent taken up from the holder and later restarted (its process ended) runs with no confined identity: the take-up
  registers its mesh endpoint with none (the held process has none to match), and the restart keeps that. Where confinement is keyed
  on an identity (a Windows AppContainer), the restarted process would then start unconfined, and its endpoint admits any process of
  the user. This was so before the take-up kept the agent's mesh flags (2026-11-29); check it on Windows, and give the restart a new
  identity with a re-registered endpoint if it holds.

- A restart of an agent taken up from the holder is given its kept shared servers' file (ADR-0133 decision 2), but `recover` does not
  bring back every launch binding (a grant whose server's process was never known, which on Windows is every one with a live server,
  or a binding whose run, project or kind no longer match): that file still names the old launch ids, so the restarted agent's
  launcher gets `unknown_launch` for those servers, while servers without a secret in it keep working. Have the kept-shared hook leave
  out a server (or the file) `SharedItems` holds no binding for (agora-86 offered to take it).

- **ADR-0118: a confined agent's hooks file.** The node writes `<data>/hooks/<agent>.json` only for unconfined agents (step 4): the data folder is closed to confined agents (#1114) and decision 8 asks for the agent's private temporary folder or a folder of its own granted read-only. Settle that place per platform (Linux Landlock, macOS Seatbelt, Windows AppContainer/Low IL) and give confined agents their hooks; until then they keep to their screen (they still get the report token and may run `agora agent report` themselves).
- **ADR-0118 step 4/5 (**human**): Claude Code's and Codex's hooks.** The writer, `flag` and the end-to-end path are built and tested with the fake agent; the shipped Claude Code manifest gets `[hooks]` only after a check on a real version (decision 9: events, stdin shape, `permission_prompt` matcher, and how it runs a hook command on Windows, whose quoting is POSIX today; no hooks file is written on Windows until then,
`agora_platform::HOOK_COMMANDS_POSIX`). Codex waits on its own check.
- **Secret-bearing starts before the hub's list (decision, ADR-0133 decision 3).** A binding taken back after a node restart grants
  nothing until the node has read the hub's list since it started (`verifying`); a fresh binding (an agent started after the restart)
  is granted from the items kept on disk at once, also while no hub answers. Decision 3 says a node that cannot refresh trust refuses
  a fresh secret-bearing instance until it can verify the current item: gating every grant would also stop a node without its hub from
  starting such servers for new agents (nodes are autonomous). Also open: a version the hub has replaced is granted until the new one
  is fetched (the binding's `item_hash` is not compared with the hub's listed hash). The maintainer's call.
- **A pickup claim across a holder reattachment (decision).** ADR-0124 keeps only a pending handoff's claim when a node restarts and
  its holder keeps the run; every other claim follows the old cleanup. So a task an idle agent took with `task_take_next` (ADR-0131) is
  released at the node's `NodeOnline` even though the same process goes on working on it: the task is open and still marked, any
  allowed idle agent can take it, and the same run asking again gets `claimed` and a second `TaskPickedUp` (pinned by
  `hub_dial.rs` `a_run_taken_up_again_by_a_restarted_node_recovers_its_sequence`). ADR-0131 says a temporary disconnect releases
  nothing; whether a retained run keeps its pickup claims (an ADR-0124 amendment, then the board change with a review) is the
  maintainer's call.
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
- **Shared items after a crash restart** (review of 553cd461): items revoked between an agent's crash and its restart are still given
  until the agent's next real start (the restart reuses the first launch's arguments); a secret server's launcher is judged again at each
  instance (ADR-0133), so only servers without a secret and skills keep what they had. An agent the holder kept through a node restart
  gets its secret servers' bindings back (ADR-0133), but its started-with list (`AgentStarted.shared_items`) is not restored: the node's
  record of what it was given starts empty after the restart.
- **Shared server launcher, residuals** (review of 36ded6a8): a launcher killed outright leaves its server (its own process group) running
  until its input closes (`PR_SET_PDEATHSIG` in a `pre_exec` in agora-platform would end it on Linux); the group kill after the server
  was reaped could in theory hit a reused group id in that instant (signal before reaping, `wait_unreaped`).
- **Shared skills, smaller gaps** (review of 5c7c1410): a kind with `[skills]` but no `[mcp]` (or no mesh endpoint) gets no skill,
  since the shared items are handed out with the mesh server; every agent's plugin folder is named `shared`, which would clash with a
  person's own plugin of that name in Claude Code.
- **Shared MCP servers for Codex and WrongStack** (ADR-0122 step 3b): Codex takes MCP servers only as `-c mcp_servers.NAME...` overrides,
  which would put a filled secret on its command line (readable by other processes of the machine); find a way that keeps secrets off
  the command line (its config file under a node-owned `CODEX_HOME` overlay, or an env var it reads) and check it on a real version
  before its manifest gets a `shared_flag`. WrongStack's `--mcp-config` has not been checked for a second file either.
- **The hub's own CA is not name-constrained**: a person who adds it to a device's trusted roots to silence the warning trusts it for
  every site. Constrain new CAs to the hub's names, and steer people to `agora remote tailscale --serve` (a real certificate) first.
- **Durable node handoff writes**: the node writes, syncs and prunes records while it holds the broker mutex. Measure worst-case contention before moving I/O out of the lock.
- **Board handoffs and members** (**decision**): a handoff made with the hub board's `handoff` tool is stamped `producer_id: "hub"`, so
  `Scope::admit` hides it from a member even when both ends are theirs (`lease_visible` special-cases the hub id; messages and handoffs do
  not).
- **Helper-start request race** (node): the re-announce path can send a request between `approvals.request_start` and `requests.insert`
  (`spawn.rs`); decided in that window, it is filed afterwards and never expires.
- **Linked-worktree pinning and a rewritten `commondir`** (needs a proof): with git 2.53, refs (`HEAD`, `refs/heads/<wt>`) may still
  resolve through a rewritten `commondir`; the test checks config and hooks only.
- **Confinement on Linux, residuals of #1146:** a grant that leads below a closed path (anything inside the node's data folder) passes
  both checks (no no-follow walk like macOS's #545); where `/home` links into `/var` (Fedora Atomic), the default `/var` read grant holds
  the node's folder and every confined start is refused (needs a design: leave the home folder out of that grant).
- **Stop during a pending restart** (control.rs, needs a proof): may emit a second `AgentExited(i32::MIN)` and `TerminalClosed`.
- **`pump`'s lag path** (control.rs, needs a proof): after a restart the resync can reach the next process's handle; likely needs a
  launch-id check.
- **Held terminal end check:** a `list` round trip to the holder on the terminal's actor thread (at most once a second while output
  flows); a hanging holder can stall a busy held terminal for up to 10 s. Learn of a held program's end off that thread.
- **Pairing client** (not proven): a dial timeout while a name lookup runs on the blocking pool can make `agora join` outlast its wait by
  the resolver's timeout; shut the runtime down without waiting.
- **Fleet answer** (F182x, suspected): an offline machine keeps its last `agents_running` while none of its agents are listed; two
  clones differing only in case on one older node get commands in the latest clone's spelling; a `Repo.GIT` remote does not fold
  (`.git` stripped case-sensitively).
- **Title rules** (#1204): the stale title after a denied or escaped approval and after Esc mid-turn is not captured (**human**: real
  captures).
- **`ask` to an agent on another machine** answers `mesh.recipient_unknown` (mesh-tools.md: `ask` stays node-local), although
  `agents_list` shows that id; a code that says the target is on another machine would explain it (seen from mac, 2026-11-26).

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

- `apps/web` e2e "The same plugin sandbox checks under WebKit": `a plugin taking the focus while not in use cannot keep it` failed once
  on CI run 46261157676 (88840a0c, a node-only commit): `stopped: ""; frames left 1`. Not looked into yet.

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

- `crates/agora-tui/tests/history_replay.rs:166` `a_fresh_pane_holds_the_replayed_history_and_a_resize_refeed_does_not_repeat_it`: once on
  CI macos (run 46143422617, ea6982e5, a web-only commit; 6e01c433's macos passed): after the resize to 60x7 the screen still lacked
  "probe redrawn" (the redraw had not arrived when it was read). Prove whether the test reads before the refeed lands before widening
  any wait.

- `control::a_prompt_never_given_to_a_full_adapter_input_is_taken_back` (tests/control.rs:2721, "the adapter's input never filled"): 1 in
  1 full `agora-node` run on blackview on 2026-11-28 (the shared checkout's audit changes on 6e01c433+), 3 of 3 alone; the setup's
  5 s wait for the adapter's input to fill likely loses to a loaded machine.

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
- `doctor::tests::a_version_probe_that_does_not_end_is_killed_and_counts_as_not_working` on Ubuntu (doctor.rs:1338): timing. Again on CI run 46220332342 (bc83fd57, a docs-only commit): the probe answered `None` where `Some("fake 1.0")` was expected.
- Windows `control.rs` timing: one more test seen on 0.3.40's main runs, name not recorded (the stuck-write test's 5 s budget is
  now 20 s).
