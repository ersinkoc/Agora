# 0118. A terminal agent can report its own state through its mesh socket
Status: Accepted
Narrowed by [ADR-0200](0200-needs-you-answers-a-terminal-agents-question-in-place.md) (2026-12-21): decision 7 holds for the report, and a new request line may ask the person; decision 9's "prints nothing" becomes "prints only what the node verified".
Date: 2026-11-26
Accepted: 2026-11-27 (maintainer approval in chat).

Touches ADR-0006 (append-only: no change to `schema/`), ADR-0020 (approvals are user-signed and verified on the node), ADR-0031 and
ADR-0075 (the per-agent mesh endpoint), ADR-0047, ADR-0050 and ADR-0083 (confined agents and the sockets they may reach), ADR-0057
(typing a helper's first prompt needs the live screen), ADR-0060 (session ids on a command line), ADR-0094, ADR-0095 (a dispatch looks
at the live screen), ADR-0117 (screen detection timing), PR #1198 (the `reported` flag), `docs/specs/agent-manifest.md` (`[hooks]`),
`docs/specs/mesh-tools.md`, `docs/specs/error-codes.md`, `crates/agora-core/src/agent.rs` (`Agent::observe`) and the threat model
(T4, T6, T11).

## Context

A terminal (L1) agent's state comes from its screen. Structured agents (ACP through the bridge, L3 adapters) report their own state,
and that report wins: `Agent::observe` ignores every screen reading once a state was reported, until the process restarts. The node
has `Supervisor::report_state` for "a state the agent itself reported (hook, ACP, adapter)", but no production caller for terminal
agents: only tests call it (`crates/agora-node/tests/supervisor.rs`). PR #1198 made the node say where a state came from
(`AgentStateChanged.reported`, already defined in `events.proto` as "True when the agent or an adapter reported it"). When only the
source changes (an agent report of the state the screen already showed), #1198 sends `StateChanged` again with `reported: true`; a node
fact that leaves the state as it was sends nothing, because a second `Blocked` or `Done` would be news to the hub's notifier, which
notifies on every `Blocked`/`Done` event and dedupes only for 60 s (`agora-hub::notify::DEDUPE_MS`).

The manifest has a `[hooks]` section (`install = "builtin:example"` in the spec's example) that the engine parses and ignores
(`crates/agora-adapters/src/manifest.rs`, P4-05 "Not done: hooks").

A comparable agent workspace, another terminal multiplexer for coding agents (its public design was read, no code was taken), installs hooks into the
configuration of 18 agents and lets any agent call `pane report-agent --source --agent --state --seq [-- <resume argv>]` (study of
2026-11-25, section G3). A sequence number drops late reports, and an approval visible on screen overrides a stale "working" from a
hook. Agents then get exact state without a change to that workspace.

What the agents offer, as far as checked here:

- **Claude Code 2.1.332:** `claude --help` lists `--settings <file-or-json>` ("Settings file or JSON string to load more settings
  from") and `--bare`, which skips hooks (checked 2026-11-26). Its hook events (`SessionStart`, `UserPromptSubmit`, `PreToolUse`,
  `PostToolUse`, `Notification`, `Stop`, `SessionEnd`), the JSON each hook gets on standard input (with `session_id`), and the
  `Notification` matcher values (such as `permission_prompt`) are from its documentation and **unverified** on a real run. A
  `PreToolUse` hook that exits with code 2 or prints a decision can block or allow a tool, so a hook Agora ships must never do either.
- **Codex 0.172.0:** `codex features list` shows `hooks` as stable and on, and `-c key=value` overrides any config value (checked
  2026-11-26). The config keys and event names of its hooks, its `notify` program setting, and whether a hook given by `-c` triggers
  the trust review dialog are **unverified**. Codex 0.167 showed a "hook needs review" dialog for a lifecycle hook in the user's config
  (fixture `codex/hook_review.screen`, read as blocked), so a shipped hook may make every first start wait for the person.

Constraints:

- The local control socket is the owner's full-power endpoint and is closed to confined agents (ADR-0082). Each agent already has its
  own owner-only mesh endpoint (`<node dir>/m/<agent id>.sock`, `docs/specs/mesh-tools.md`): whatever connects to it is that agent,
  confined agents may reach it (ADR-0083 allow-list), and `agora mesh stdio` already runs from inside the agent. On Linux another
  agent of the same user can still connect to it (threat model, ADR-0082 row).
- Mesh content is untrusted data and never approves anything (T4). A report is the agent's own word about itself, at the same trust
  level as what it prints on its screen.
- A wrong `idle` is the dangerous direction. A visible permission question must not be hidden by a stale report.

## Decision

1. **The channel is the agent's own mesh endpoint.** The node answers one new JSON-RPC method on each per-agent endpoint,
   `agora/report_state`. It is not an MCP tool: it is not in `tools/list`, so the model is not offered it as a tool. It is accepted
   on a fresh connection without `initialize`, answered, and the connection is closed. The same endpoint on Windows, with its
   per-agent identity.

2. **A per-run token in the agent's environment.** The node sets `AGORA_AGENT_SOCKET` (the endpoint's path) and
   `AGORA_REPORT_TOKEN` (32 random bytes, hex) for a terminal agent with verified, configured hooks. A replacement process
   receives a fresh token. The node keeps the reporting token and the last accepted sequence in memory for the current
   process. After taking up a holder-backed terminal, the node uses screen detection until it launches a replacement process
   with a fresh reporting token. A report must carry the token of the agent's current run.
   [Seventh-round decision 19](../backlog/decisions.md#decided-waiting-on-the-build), option (a), accepted 2026-12-13 by the maintainer (t-6784).
   - What the token does: a report from an earlier run (a hook still running after a restart) is refused; a report sent to another
     agent's endpoint without that agent's token is refused. That protects where an agent can connect to a neighbour's socket but
     cannot read the neighbour's environment: a confined agent on a Linux kernel without pathname-socket control (ADR-0083), when its
     confinement keeps it out of other processes' `/proc` entries; build step 2 checks which confinement profiles do.
   - What it does not do: an unconfined process of the same user can read another process's environment (`/proc/<pid>/environ` on
     Linux). Same-user, unconfined processes are not a boundary (T11); confinement is.
   - Everything the agent starts inherits the variables (its shell, its tools, a nested `claude -p`), so they can report as the agent.
     Decision 6 drops reports about another conversation.
   - Reporting is enabled for configured, verified hooks unless node policy sets `agents.self_report = off`. With the policy off,
     the node omits the variables and refuses reports.

3. **The report carries a state and an order, nothing else.**
   `{"token": "...", "state": "working" | "blocked" | "idle" | "done", "seq": <u64>, "session_id": "..." (optional)}`.
   - `unknown` cannot be reported. No resume command, no text, no approval, no permission decision: a resume command line passed by the hook is not
     taken (a command line from an agent would be a way to run something on the next restart; `[resume]` stays in the manifest).
   - `seq` orders reports of one run: a report whose `seq` is not greater than the last accepted one is dropped (hooks run as
     separate processes and can arrive out of order). `agora agent report` fills it with the wall clock in microseconds when the caller
     gives none.
   - Bounds: the request line at most 4 KiB; `session_id` must pass `argv_safe` (ADR-0060); at most 20 reports per second per agent,
     the rest refused.
   - A refusal is the stable error `agent.report_refused { reason }`, `reason` one of `token`, `stale`, `state`, `rate`, `session`,
     `disabled`, `not_terminal` (an adapter or ACP agent reports through its own protocol). A report that is accepted but changes
     nothing is answered as accepted.

4. **Precedence: the report is fast, the screen corrects it.** A hook report is a new source between the screen and an adapter's
   report. `agora-core` gets `StateSource::Hook`; `Agent::observe` keeps its rules for `Screen` and `Reported` (structured agents are
   unchanged), and adds:
   - **A screen `blocked` beats a hook.** A screen reading of `blocked` replaces a hook's `working`, `idle` or `done` at once. A
     visible question is the strongest evidence there is.
   - **A hook `blocked` holds** against screen readings of `working` or `idle` until a later hook report, or until input was written
     to the terminal and the screen then reads something other than blocked, or until the screen read the same other state on every
     check for `trust_ms`. If the screen matches no rule (a dialog the rules do not know), the hook's `blocked` stays.
   - **A hook `working`, `idle` or `done`** is replaced by a different screen reading only when every check read that state for
     `trust_ms` with no hook report in between. Screen `idle` agrees with a hook's `done` and changes nothing. This recovers from a
     missed hook (Claude Code runs no `Stop` hook when the person interrupts a turn, per its documentation; unverified).
   - **Node facts outrank both** (exit, stop and crash). A replacement agent process starts a new run and discards the old token
     and report state. Node restart with a surviving process follows the reattachment rule in decision 2.
   - `trust_ms` is `[hooks] trust_ms` (default 5000, 1000..=60000). ADR-0117's timing gate applies to screen readings only; a hook
     report is not flicker and is applied at once.
   - A screen reading that takes over sets `reported: false`; a hook report sets `reported: true`. The existing meaning of the field
     is kept.

5. **One event per real change, so no repeated notifications.** For the hook source, a report of the state the agent is already in
   sends no event, and the `reported` flag on the wire stays as it was (unlike an adapter report, where PR #1198 re-announces a change
   of source alone). Inside the node it still counts: the agent's source becomes `Hook` and the `trust_ms` window starts again, so the
   precedence of decision 4 follows the latest word whichever source spoke first. The wire flag therefore says where the state came
   from when it last changed. A screen reading of the current state sends nothing either. So `Blocked` or `Done` reaches the hub once per
   real transition, whatever mix of hook and screen produced it; a hook that fires twice for one dialog, or a hook and the screen
   agreeing a second apart, sends nothing more. Real repeats (blocked, answered, blocked again) are real transitions and go through
   the hub's 60 s dedupe as today.

6. **Session ids: only the agent's own conversation.** A report that names a `session_id`:
   - for a kind whose node chooses the id (`[session] id_args`, Claude Code), is dropped whole (state included, `reason = session`)
     when the id is not the one the node holds: it comes from another conversation, such as a nested `claude -p` or a subagent;
   - for a kind that learns its id from a file (`[session.file]`, Codex), sets the id only when the agent has none and no other agent
     holds it (the rules of `report_found_session`), and never replaces one; a report naming another id than the one held is dropped
     whole.
   A report without `session_id` is taken as the agent's own. Agora's own hooks are in a file only this process loads (decision 8), so
   a nested `claude -p` runs none of them. The check also applies to the person's hooks and other callers. Keep the session mismatch
   refusal through Claude Code's `/clear`. Review this decision after a real capture shows what changes and how Resume should follow it.

7. **A report never approves, types or dispatches.**
   - It creates and resolves no approval. A hook's `blocked` shows the agent as needing the person, as a screen `blocked` does; the
     question is answered in the terminal, as today.
   - Typing a helper's first prompt (ADR-0057) still needs a fresh look at the live screen matching `[[ready]]` and the rules
     detecting idle; a dispatch (ADR-0095) still uses `terminal_readiness`. A reported `idle` satisfies neither.
   - `agent_wait` (ADR-0057) waits on the agent's state as shown, so a helper reporting `idle` ends its parent's wait. The parent
     learns nothing more than that word; a helper could already print an idle-looking screen.

8. **The manifest's `[hooks]` section is interpreted (engine 7).** An older engine keeps ignoring it, so it needs no `min_engine`.
   ```toml
   [hooks]
   format = "claude_settings_json"         # the writer; one format per configuration shape (decision 9)
   flag = ["--settings", "{hooks_file}"]   # added to the launch command, as [mcp] cli_flag is
   session = "session_id"                  # optional: dotted path in the hook's stdin JSON that holds the session id
   trust_ms = 5000

   [[hooks.event]]
   name = "UserPromptSubmit"
   state = "working"

   [[hooks.event]]
   name = "Notification"
   matcher = "permission_prompt"
   state = "blocked"
   ```
   - The node writes `{hooks_file}` as a per-run file it owns (owner-only, removed when the run ends), which the agent may read and a
     confined agent may not write, never in the worktree and never in the person's home configuration. Where it lives under each
     platform's confinement is settled in build step 4: not inside a folder the node keeps closed to agents (its data, manifests or
     socket folder, #1114), so either the agent's private temporary folder or a folder of its own granted read-only. Passing the
     same JSON inline (`--settings` also takes a JSON string) avoids the file, but not where the program is started through a batch
     file on Windows, whose argument quoting is restricted (T45). The person's own settings and hooks still apply; Agora's are added
     for this process only and are not inherited by other runs of the tool.
   - Each hook command is `<agora> agent report --state <state> --event <name> [--session-from <path>]`, the absolute path of the
     running `agora` (as `{mcp_command}`). The command reads at most 64 KiB of the hook's standard input, takes only the `session`
     path from it, prints nothing, and **always exits 0** within its timeout (2 s), also when the socket is missing or the report is
     refused. It can therefore never block a tool, allow a tool, or add text to the conversation. The written hook entry sets the
     tool's own timeout to 5 s.
   - Validation: at most 16 events; `name` and `matcher` at most 64 printable characters; `state` one of the four reportable states;
     `flag` holds `{hooks_file}`; unknown keys refuse the section. `install = "builtin:..."` in today's spec example is replaced (it
     was never read).
   - A program in a run with those variables can also call `agora agent report` itself. The node applies the same run, session
     and ordering checks.

9. **Hooks shipped for Claude Code and Codex, each after a check on a real version.**
   - **Claude Code** (`format = "claude_settings_json"`: the `{"hooks": {EVENT: [{"matcher": ..., "hooks": [{"type": "command",
     "command": ..., "timeout": 5}]}]}}` shape, passed with `--settings`): `SessionStart` → `idle` with the session id,
     `UserPromptSubmit`, `PreToolUse` and `PostToolUse` → `working`, `Notification` with `permission_prompt` → `blocked`, `Stop` →
     `idle`. `--settings` is checked on 2.1.332. Verify the events, the stdin shape and the matcher on that
     version (a scratch folder, a one-word prompt and a refused `touch probe.txt`) before the manifest declares them. Record the
     version in a comment, as for launch flags. A start with `--bare` runs no hooks and falls back to the screen.
     **Amendment A** (2026-11-30, the maintainer: "evet", after the macOS check of 2.1.332,
     `docs/reviews/2026-11-30-claude-code-hooks-macos.md`): `PermissionRequest` → `blocked` as well. It fires as the question appears,
     where `Notification` with `permission_prompt` comes about 6 s later; both stay, so an older version without `PermissionRequest`
     is still read. The check on that version is done on macOS (events, stdin with `session_id`, the matcher); Windows is not checked.
   - **Codex**: a format for `-c` overrides is added only once a real 0.172 (or later) run shows the hook keys, the events, and that a
     hook passed this way does not stop every start at the review dialog. If it does, no Codex hook ships and Codex stays on screen
     and title rules (PR #1204). Its `notify` program (turn finished) is the fallback to check.
     **Checked 2026-12-04** with a login on 0.172.0 (K23, `docs/reviews/2026-12-04-codex-hooks-real-login.md`). A hook given with `-c`
     meets "Hooks need review" at its first start only. The trust is kept in the person's config, by event, position and content, so
     a command line that is the same for every agent is reviewed once per machine. The events run with `session_id` on standard
     input. `PermissionRequest` comes as the question appears; a refused question runs `Interrupt` instead of `Stop`; `SessionStart`
     waits for the first prompt. `notify` also runs for Codex's own title request, under another thread id. The maintainer decided
     on 2026-12-05 (`docs/backlog/decisions.md`, ae84844fa) that Codex's hooks ship with one review per machine; built as step 6 below.
   - WrongStack ships no hooks (none known); it has an ACP kind.

10. **Schema and protocol: no change to `schema/`.** `AgentStateChanged.reported = true` already means the agent reported the state;
    the hub, the window and the event store need nothing new. Additions, all append-only: the local method and the two variables in
    `docs/specs/mesh-tools.md`; the error code `agent.report_refused` in `docs/specs/error-codes.md`; `[hooks]` in
    `docs/specs/agent-manifest.md` (engine 7) with the precedence rules replacing "Reported state (hooks, ACP, adapter) always
    overrides rule results"; the policy line in `docs/specs/protocol.md` beside the other node policy lines; a new threat-model row.

## Alternatives considered

- **The local control socket (`agora agent report` as an owner command).** It is the owner's endpoint, closed to confined agents and
  able to do far more than set one agent's state.
- **An MCP tool on the mesh endpoint.** The model sees every tool in `tools/list` and can be told by injected text to call it; a
  method only the hook command uses keeps it out of the model's tool list. (A model that runs shell commands can still run
  `agora agent report`; decision 4 bounds what that achieves.)
- **A separate report socket per agent.** One more endpoint per agent, one more sandbox allow-list entry, the same identity.
- **Writing hooks into the person's configuration (an "integration install" command).** It edits files the person owns, applies to every
  run of the tool including runs outside Agora and nested ones, and a write in the worktree replaces the file (`write_in_worktree`),
  which would drop the person's own project settings.
- **Hook reports as sticky as an adapter's.** A stale `working` would hide a permission question on screen until the process ends.
- **Screen always first, hooks only fill "no opinion".** Loses most of the gain: the screen already has an opinion most of the time,
  often a slow or wrong one.
- **A token alone, over loopback TCP.** Any local user could connect; the per-agent socket is owner-only and is what confinement
  already allows.

## Build order

1. `agora-core`: `StateSource::Hook` and the precedence of decision 4, with unit tests (no I/O, injected clock for `trust_ms`).
2. `agora-node`: the method on the per-agent endpoint, the per-run token and the two variables, the refusals and the rate limit, the
   session rule, the policy line; `agora agent report` in the `agora` binary. Spec, error code and threat-model row in the same commit.
3. `agora-fake-agent` gains a step that sends a report; integration tests below.
4. Manifest engine 7 `[hooks]` and the `claude_settings_json` writer; the Claude Code manifest's hooks after the check on a real
   version, with a golden file of the written settings.
5. Codex, only after its check (decision 9).

Ship each step in its own commit.

## Verification

- **Unit (`agora-core`):** screen `blocked` replaces hook `working`; hook `blocked` holds against screen `idle` and ends after input
  plus a non-blocked reading; screen `idle` replaces hook `working` only after `trust_ms` with no report between; hook `done` and
  screen `idle` agree; adapter reports keep their old rules.
- **Integration with `agora-fake-agent`** (never a real agent):
  - a report with the right token sets the state with `reported: true`; the wrong token, another agent's endpoint, and a token of the
    previous run (after a restart) are refused with their reasons and change nothing;
  - out-of-order `seq` is dropped and the 21st report in one second is refused with `rate`;
  - a terminal process taken up from the holder uses screen detection until its next launch. Its old reporting token is not restored;
  - two `blocked` reports and a screen `blocked` for one dialog produce exactly one `AgentStateChanged` in the event log;
  - a report naming another session id for an `id_args` kind is dropped whole;
  - a reported `idle` does not let the node type a helper's first prompt while the screen shows a dialog;
  - a confined agent (where the platform confines) can report through its own endpoint and cannot reach the control socket;
  - `agora agent report` with no socket, a dead socket, or a refusal prints nothing and exits 0 within 2 s.
- **Manifest:** validation of `[hooks]` (17 events, a bad state, a `flag` without `{hooks_file}`, an unknown key); the written
  Claude Code settings file equals its golden file; the file is owner-only, outside the worktree, not writable by a confined agent,
  and removed when the run ends.

## Open questions

The maintainer resolved these questions on 2026-11-27.

- Use `idle` for the ordinary Claude Code end of turn and five seconds as the initial trust window.
- Enable reporting for verified, configured hooks with the node policy opt-out in decision 2.
- Keep the existing client source label. Test same-state events at the node and hub before considering a second notifier filter.
- Keep Codex hooks disabled while their startup waits at the review dialog. (Resolved 2026-12-05: the review is asked once per
  machine, so they ship; see step 6.)
- Keep the session mismatch check through `/clear` and the holder reattachment checks in decision 2.

## Status of the build

1. Step 1: done (2026-11-28). `agora_core::StateSource::Hook` and the precedence of decision 4 in `Agent::observe_at` (the caller's
   clock in ms): a hook report is applied at once and restarts its window; a screen `blocked` replaces it at once; a hook `blocked`
   holds until `Agent::input_written` and then a screen reading of another state, or until the screen read the same other state on
   every check for `trust_ms` (`Agent::set_hook_trust_ms`, clamped to 1000..=60000, default 5000); a hook `working`, `idle` or `done`
   gives way to a different screen reading only after `trust_ms` of it; screen `idle` agrees with a hook's `done`; a screen with no
   opinion keeps the hook's state; reported states (adapters, structured agents, node facts) outrank hooks; a new process forgets the
   hook. `Agent::observe` (no clock) never lets the screen outlast a hook. Unit tests in `crates/agora-core/src/agent.rs`. Not wired
   yet: the node's endpoint method, token and policy (step 2).
2. Step 2: built (2026-11-28). The node takes `agora/report_state` as the first line of a connection on each agent's own socket,
   answers and closes it (`crates/agora-node/src/mesh_server.rs` `report_reply`, `StateReports`); the supervisor judges it
   (`Supervisor::report_hook`: `not_terminal`, `disabled`, `token` compared in constant time, `rate` 20 a second counted after the
   token, `state`, `session` by decision 6, `stale`) and applies it as `Origin::Hook` (decision 5: the same state again sends nothing;
   a screen reading that takes over says `reported: false`). A kind with `[hooks]` (parsed and validated now, `HooksSpec`; the writer
   and `flag` are step 4) gets `AGORA_AGENT_SOCKET` and `AGORA_REPORT_TOKEN` at each launch, the token carried by the process's
   `TerminalHandle`, so a restart or resume gets a new one and a process taken up from the holder has none (screen detection until its
   next launch; the token is not restored). The node never hands on those variables from its own environment. Input written to the
   terminal ends a hook `blocked` at the next reading of another state; a check with no opinion breaks the screen's run. Policy
   `agents.self_report = on | off` (default on; anything else, or an unreadable file, is off). `agora agent report` (dispatched before
   the command line parser, prints nothing, exits 0 within 2 s, reads at most 64 KiB of input only with `--session-from`). Error code
   `agent.report_refused`, threat-model row T80. Tests: `crates/agora-node/tests/self_report.rs`, `report_reply`'s unit test,
   `crates/agora/src/reportcmd.rs`, the policy line in `daemon.rs`. Reviewed by agora-ac (f3811dfd); a report line over 4 KiB is refused without being parsed. Not checked yet: which confinement profiles keep a confined agent
   out of a neighbour's environment (decision 2's note). macOS (checked 2026-12-01 on 27.2.1,
   [the note](../reviews/2026-12-01-macos-neighbour-report-token.md)): a confined agent cannot reach another agent's socket (`<home>/m`
   is closed); its environment can still be read through `KERN_PROCARGS2` at times, so the socket, not the environment, is the boundary
   there.
3. Step 3: done (2026-11-28). `agora-fake-agent` script frames take `report = "<state>"`, which runs `$AGORA_FAKE_REPORTER agent report
   --state <state> --event fake` as a hook would. `crates/agora/tests/self_report.rs`: through a real node and the real command, a
   kind with `[hooks]` whose screen matches no rule goes blocked, working, idle as it reports; the same script under a kind without
   `[hooks]` changes nothing (no token was given). Next: step 4, the `claude_settings_json` writer and `flag`, and Claude Code's hooks
   after a check on a real version (**human**: the check needs a real Claude Code run).
4. Step 4, the writer: built (2026-11-28), not yet used by a shipped manifest. `agora_adapters::inject::claude_settings_json` writes the
   `{"hooks": {EVENT: [{"matcher"?, "hooks": [{"type": "command", "command", "timeout": 5}]}]}}` file, each command
   `'<agora>' agent report --state STATE --event 'NAME' [--session-from 'PATH']` with every word from the manifest or the path quoted
   for a POSIX shell (golden file `crates/agora-adapters/tests/fixtures/hooks/claude_settings.json`); `hooks_args` expands `flag`. The
   node writes it at each launch as `<data>/hooks/<agent>.json` (owner-only), appends `flag`, and removes it when the agent ends (not
   for an exit that is restarted). **Placement:** an unconfined agent reads it where it is. A confined agent is given that one file read only (never a
   write: it holds commands its tool runs), and the node's own program its commands run (a kind without `[mcp]` is granted it nowhere
   else), where the system opens one file below the node's folders (`agora_platform::NODE_FILE_GRANT_WHEN_CONFINED`): Linux, whose Landlock
   grant below a closed folder opens just that file (the node refuses only a grant at or above its folders, #1114), and macOS, whose
   Seatbelt profile reopens the node's own grants (`Sandbox::node_reads`) for reading after the deny on its folders, never through a
   link (measured on macOS 27.2.1 by the macOS session, 2f885182). Windows wrote no hooks file then (since t-5183, item 9: Claude
   Code's, unconfined, in Git Bash). Test: `crates/agora/tests/self_report.rs`
   `a_confined_agents_hooks_file_drives_its_reports_too` (both confined levels, the agent's program in a folder of its own; it fails
   without the file's grant or the program's). The
   fake agent takes `--settings FILE` and runs a frame's `hook` event's commands through `sh` with the event's JSON on standard input,
   as Claude Code does: `crates/agora/tests/self_report.rs` `the_written_hooks_file_drives_the_reports_and_goes_with_the_agent`
   (blocked, working, idle through the written file, and the file gone after the stop). Left (**human**): Claude Code's `[hooks]` in its
   shipped manifest after the check on a real version, including how it runs a command hook on Windows. Review of ae8c609a (agora-ac):
   event names are `A-Za-z0-9_` and the session path `A-Za-z0-9_.` at load, so they stay plain words on any shell; no hooks file is
   written on Windows yet (`agora_platform::HOOK_COMMANDS_POSIX`: cmd.exe or PowerShell would not read the POSIX quoting); the node
   sweeps `<data>/hooks` at start, keeping only the files of agents taken up from the holder. Confinement is node-wide
   (`sandbox` level), so the node's level decides.
5. T80 tightened (2026-12-03, agora-ac's approval; from mac/agent-40's macOS check): a report, `agora/report_state` or
   `agora/report_quota`, is taken only from a process inside the agent's own tree. The socket's peer (`LocalStream::peer`) goes with the
   line to `StateReports`; the node's `HookReports` climbs its parents to the agent's process (`Supervisor::report_root`,
   `agora_platform::descends_from` within `ANCESTRY_DEPTH` 64, the supervisor unlocked) before the supervisor looks at the token, and
   refuses `process` otherwise. A reporter that was reparented is refused (the accepted cost, threat-model T80). Tests:
   `crates/agora-node/tests/report_peer.rs` (both methods from inside, from a reparented reporter and from the test process; on Linux
   the agent in a scope of its own), `crates/agora/tests/self_report.rs` `a_reparented_reporter_is_refused_though_it_holds_the_token`
   (the real `agora agent report`), `crates/agora/tests/hold_node.rs` `a_held_agents_own_reporter_is_taken_and_one_outside_its_tree_is_not`,
   and `agora-platform`'s `ancestry_tests`. macOS and Windows: `agora-platform` and `agora-fake-agent` pass clippy for both targets
   here (the node crate needs a C cross compiler for `ring`); the tests run in the pre-release CI.
6. Step 5, Codex (t-2321, 2026-12-05, after the maintainer's decision "Codex hooks ship with one review per machine"). Manifest engine
   19: `[hooks] format = "codex_config_flags"` has no `flag` and writes no file; `agora_adapters::inject::codex_config_flags` gives one
   `-c` `hooks.<Event>=[{matcher=…, hooks=[{type="command", command=…, timeout=5}]}]` per event name, each command the same report
   command as Claude Code's (golden file `crates/agora-adapters/tests/fixtures/hooks/codex_config_flags.txt`). The keys were read on
   codex-cli 0.174.0 on macOS with a scratch `CODEX_HOME` (`timeout` is whole seconds; a string there fails to load). `codex.toml`
   reports `UserPromptSubmit`, `PreToolUse` and `PostToolUse` as working, `PermissionRequest` as blocked, `Stop` and `Interrupt` as idle,
   with `session = "session_id"`; it leaves out `SessionStart` (it comes only beside the first prompt) and `notify` (it also runs for
   Codex's own title request). The arguments hold no socket, token or agent id, so Codex asks "Hooks need review" once per machine, and
   again only when the node's program path changes; its review screens read blocked, and "Continue without trusting" runs no hook and
   leaves the agent on its screen rules. A confined agent gets the node's program (no file to grant). Windows gives no hooks
   (`HOOK_COMMANDS_POSIX`). Test: `crates/agora-node/tests/self_report.rs`
   `hooks_given_as_arguments_reach_the_launch_and_write_no_file`, `crates/agora-adapters/tests/hooks.rs`. Not checked: Codex on
   macOS with a login, `PostToolUse` with a login, Windows.
7. Step 5 on Windows, Codex (t-2569, 2026-12-05, from the probe t-2450, `docs/reviews/2026-12-05-codex-hooks-windows.md`). Codex
   0.174.0 runs a hook on Windows in PowerShell when it finds one (else `cmd.exe`), and the POSIX quoting fails there. Manifest
   engine 21: `[hooks] windows_shell = "powershell"`, allowed only beside `codex_config_flags`, says so. `agora_platform::hook_shell`
   answers PowerShell on Windows only with that key and only when PowerShell is where Codex looks (`pwsh.exe`, then `powershell.exe`,
   each on `PATH` and then in its standard folder; the check is in `windows.rs`); otherwise no hooks, as before. Each command is then
   `& '<node program>' agent report --state STATE --event 'EVENT' --session-from 'PATH'`, every word in PowerShell single quotes
   with each quote doubled (the curly ones too), the program's path without `\\?\`, as a TOML string in one `-c` argument
   (`agora_adapters::inject::codex_config_flags_for`, golden file `codex_config_flags_powershell.txt`). The Unix arguments are
   unchanged byte for byte, so no machine is asked to review its hooks again. The arguments reach Codex as given whether it is a
   program (`codex.exe`) or an npm `.cmd` shim, which `cmd.exe` reads (the commands hold `&`). A confined Windows agent still gets no
   hooks (`NODE_FILE_GRANT_WHEN_CONFINED`). `codex.toml` sets the key. Tests: `crates/agora-adapters/tests/hooks.rs`
   `the_codex_powershell_arguments_match_their_golden_copy`, `crates/agora-node/tests/self_report.rs`
   `powershell_hooks_reach_a_program_and_a_cmd_shim_unchanged` (WHITE). Not checked: Codex's `cmd.exe` fallback (the node gives no
   hooks then), a real permission request or tool call on Windows, Codex with a login on Windows. The node looks for PowerShell on its
   own `PATH`, Codex on the agent's: where they differ (a `PATH` set for the kind or the account), Codex may fall back to `cmd.exe`
   while the node gave PowerShell commands; each hook then fails and the screen rules carry on.
8. Verification (t-3548, 2026-12-06). Four tests that need no account cover the last items of the Verification section. A run's
   token is refused after the node starts the program again, and on another agent's endpoint
   (`crates/agora-node/tests/self_report.rs` `a_previous_runs_token_and_another_agents_token_are_refused`). Two hook `blocked`
   reports and the screen's question then say `Blocked` once (`two_blocked_reports_and_the_screens_blocked_say_blocked_once`). A
   reported `idle` types no helper prompt while the live screen shows a question above an empty box
   (`a_reported_idle_types_no_prompt_while_the_screen_shows_a_question`). `agora agent report` prints nothing and exits 0 with no
   socket, with a socket nobody serves, and on a refusal (`crates/agora/tests/self_report.rs`
   `the_report_command_is_silent_and_succeeds_on_no_socket_a_dead_one_and_a_refusal`). A process taken up from the holder
   uses screen detection until its next launch (decision 2).
9. Step 5 on Windows, Claude Code (t-5183, 2026-12-09, `docs/reviews/2026-12-09-claude-code-hooks-windows.md`). Claude Code 2.1.340
   runs a command hook on Windows in Git Bash, the same shell the node already finds for its status line (t-823); checked with no
   account against a fake endpoint, the POSIX-quoted `/` path ran from a folder named `Program O'Brien ü`. Manifest engine 26:
   `[hooks] windows_shell = "git_bash"`, allowed only beside a hooks file format and with `[status_line] windows_bash_env`;
   `claude-code.toml` sets it. On Windows the node writes the hooks file only when `agora_platform::status_line_shell` finds Git
   Bash (one file holds both, quoted for one shell), as `agora_platform::HookShell::GitBash`: POSIX quoting, the program's path with
   `/` and without `\\?\`. Without Git Bash, no hooks; a confined Windows agent still gets none (`NODE_FILE_GRANT_WHEN_CONFINED`).
   Unix is unchanged byte for byte. Tests: `crates/agora-node/tests/self_report.rs`
   `git_bash_hooks_file_reaches_the_program_through_git_bash_unchanged` (WHITE), `crates/agora-adapters/tests/hooks.rs`. A real run
   through a scratch node showed all seven events of `claude-code.toml`, `PermissionRequest` and `Notification` among them, run
   in Git Bash, the node's state following. Not checked: a `"shell": "powershell"` form for machines without Git Bash (a hook field
   2.1.340 has; an older version would run such a command in bash).
10. ADR-0175 decision 1 (t-6330, 2026-12-12) changes decision 8's "prints nothing". The hook command still exits 0 within 2 s and
   never blocks or allows a tool. But for an event the manifest gives a `mail` part (engine 33), it names its event in the report, and
   when the node answers with the run's mail it prints the tool's hook output: the node's fixed line and a count, nothing else (a line
   added to the model's context, or a blocked stop). The command line is unchanged, so Codex's review of its hooks holds. See
   `docs/specs/mesh-tools.md` and ADR-0175's build status.
11. Decision 8 on Windows (t-10581, ADR-0050 Amendment D). A confined Windows agent with a hooks file (Claude Code, through Git Bash
   as item 9 says) is given it: not through `read`, but by handle for as long as its run lives (`Sandbox::hook_settings`,
   `agora_platform::HOOK_SETTINGS_BY_HANDLE`). The file is `<data>/hooks/<agent>.<16 hex>.json`, a fresh name at each start (an earlier
   run's grant can hold its file, and nothing can be renamed over it then), and the earlier one is removed. A start whose grant is
   refused starts once more without the file's arguments, without the grant and without its report socket and token, with the same
   identity and confinement otherwise: its state is read from its screen, and the node's log says why. At each start, before any agent,
   the node takes back the grants of runs an ended node left (`sweep_hook_grants`); `agora doctor` names each grant it keeps
   (`hook-grant-kept`). Hooks given as arguments (Codex) keep a confined Windows agent to its screen: Codex runs them in PowerShell,
   which does not start in a confined agent (ADR-0050's note of 2026-12-14, t-6742), so they would fail on every event (t-10760). Tests:
   `crates/agora-platform/tests/winhook_settings.rs`, `crates/agora-node/src/supervisor/tests.rs` `hook_settings_by_handle`,
   `spawn_plan.rs` `a_launch_without_its_hooks_file_keeps_everything_else`, and through the real node (S4)
   `crates/agora/tests/self_report.rs` `a_confined_windows_agents_hooks_file_is_granted_by_handle_and_read`: the confined agent reads
   its file and runs each event's hook. The hooks do not report yet: Claude Code runs them in Git Bash, and msys does not start under
   Windows confinement (`0xC0000142`, ADR-0050), nor does PowerShell 7 (`docs/reviews/2026-12-11-pwsh7-confined.md`); until one
   does, a confined Windows Claude Code agent is read from its screen as before. Not checked: a real Claude Code build confined.

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- Claude Code's `[hooks]` section ships in `manifests/agents/claude-code.toml`.
- On holder take-up, the node uses the terminal's screen until the agent starts its next process. The reporting token and
  sequence are runtime state, so take-up does not restore them from disk or from the holder (decision 2, t-6784).
- `mesh_server.rs` and `daemon.rs` are now the folders `crates/agora-node/src/mesh_server/` and `daemon/`.

## Amendment B (Accepted): follow a primary terminal session after a conversation switch

Status: Accepted by the maintainer 2026-12-15 (t-7224, #1285).

On 2026-12-15, Claude Code 2.1.346 in an interactive macOS scratch terminal reported
`hook_event_name=SessionStart` with `source=startup` at launch. After `/clear` it reported
`source=clear`, and after choosing an earlier conversation in `/resume` it reported
`source=resume`. Each switch changed `session_id` from the immediately preceding id.
All three events had a session id. The capture kept event names, sources, and the change
indicator only.

Amendment to decision 6

- A node may adopt a different id from its primary, interactive Claude Code terminal session
  when a node-installed `SessionStart` hook reports `resume` or `clear`. The report must use
  the current run's valid token, pass the existing freshness checks, and be attributable to
  the primary session. Child, subagent, and one-shot sessions may never change the held id.
  An event name or source supplied by the reporter is insufficient to establish its origin.
- Verify that the new id is valid, belongs to the primary session in its own project, and is
  held by no other agent. Check ownership and update the held id together so a forged report
  or a concurrent switch cannot move another agent's session. When attribution or ownership
  cannot be verified, keep the current id and refuse the switch.
- Record the previous id in the node's owner-only audit when the new id is adopted. Resume
  and restart then use the newly held id. The audit needs no transcript contents or paths.

Before implementation, demonstrate how the node distinguishes the primary hook from a child
that inherits the run's environment. Verify both switch sources, stale and wrong-run tokens,
a competing owner, and child and one-shot reports with fake agents.

## Amendment C (Accepted) — attribute Windows conversation switches to the primary terminal

Status: Accepted 2026-12-15 by the maintainer, in the conversation with the leader (t-7283); the earlier status was Proposed.

On WHITE with Windows 11 and Claude Code 2.1.347, the reporting process was three
generations below its Claude process under Git Bash (20 of 20) and two under
PowerShell (5 of 5). Nested and one-shot sessions added seven to eight generations
between the reporter and the outer Claude process (30 of 30). A Git Bash tool
invocation also produced the hook's three-generation depth and process names in
one case. The nearest shell wrapper carried the installed command in the hook case
and a generated shell snapshot command in the tool case. Before this amendment,
the direct-parent check kept the held id on Windows.

On WHITE, Claude Code 2.1.348 appended a line feed followed by
`; if (-not $?) { if ($LASTEXITCODE -eq 2) { exit 2 } }` to its PowerShell
`-Command` argument. The Windows check removes that exact suffix only for
PowerShell and compares the remaining command with the installed hook. An
unrecognized suffix leaves the held session unchanged.

For a Windows `SessionStart` report with source `clear` or `resume`, require both
pieces of process evidence:

1. Follow OS-reported parent links from the reporting process. Reach the tracked
   terminal process within four parent hops.
2. Require the nearest shell wrapper to carry, as its complete command argument,
   the exact command the node installed for this run's `SessionStart` hook. Decode
   the argument using the wrapper's calling convention and compare it as text.
   If ancestry, the wrapper, or its command argument cannot be verified, keep the
   held id.

Amendment B still requires the current run's token, freshness, the launch folder
and account, a valid session id, and atomic ownership checks. A successful switch
records the previous id in the node's private audit. Diagnostics may report which
check failed and omit wrapper command lines, arguments, and tokens.

The process and command checks distinguish accidental reports. A process running
under the same account with access to the run token can also present matching
process metadata. See T150 in the [threat model](../security/threat-model.md).

Before accepting the implementation, verify both switch sources on WHITE for the
supported launch shells. Cover ordinary tool invocations with the same depth,
nested and one-shot reports, unreadable process metadata, stale and wrong-run
tokens, and a session held by another agent.

## Amendment D (Accepted): follow the id Claude Code continues under after a node-launched resume

Status: Accepted 2026-12-17 by the maintainer, option 1 (the node chooses the id it resumes under), relayed by the leader
(agent-224); the earlier status was Proposed (agent-42, from the doctor audit). Option 2 is built only if option 1's capture shows
that Claude Code does not take the flags together.

The capture is in [2026-12-17-claude-resume-forks-the-session-id.md](../reviews/2026-12-17-claude-resume-forks-the-session-id.md).
On gmktec-ubuntu, with Claude Code 2.1.348, two agents the node started with `claude --resume <held id>` (the manifest's
`[resume] argv`, with no `--fork-session`) went on under a new session id. Claude Code created the new id's transcript at the
agent's first turn, 15 minutes after the launch. The file starts with a copy of the old transcript's last compacted segment. The
launch's `SessionStart` (`source: resume`) came before that file existed. Amendment B's check "a resumed transcript must already
exist" therefore refused it, and every later report named an id the node does not hold. The node keeps the old id, so its next
restart resumes the conversation as it was at the previous restart. An automatic compaction keeps the id: it is not the cause.

Proposed decision, in order of preference:

1. **The node chooses the id it resumes under** (no adoption at all). The node already chooses the first id (`[session] id_args`,
   `--session-id {session_id}`). If Claude Code accepts `claude --resume <held> --fork-session --session-id <new>`, the manifest's
   resume argv says so: the node writes the new id into the ledger before the launch, as it does for a first start, and the
   reports then name the id the node holds. This changes only the claude-code manifest and the resume path's placeholders, so
   agents stay data. Before it is built, capture on a scratch agent (it needs the person's OK) that the flags work together on
   the supported versions, that the new transcript uses the given id, and what happens on a version that ignores one of them.
2. **Otherwise, a resume candidate waits for its transcript.** A launch `SessionStart` with `source: resume`, on a run the node
   itself started with `[resume] argv`, whose new id has no transcript yet, is kept as the run's one pending candidate. It is not
   refused. Every check of Amendment B and C applies when it arrives (token, primary-hook attribution, launch folder and account,
   a valid id, no other holder). The node adopts the candidate at the first later report from the same run that names it, once
   its transcript exists in the run's account and project and begins with entries of the held id's transcript. Ownership is
   checked and the held id updated together, as in Amendment B, and the audit records `source: launch-resume`. A new run, an end
   of the run, or a report naming any other id drops the candidate. Nothing about child, subagent or one-shot sessions changes:
   they may never move the held id.

Either way, the ledger's `session_mismatch` flag is cleared when the held id changes, so `agora doctor` stops naming an agent
whose conversation was followed. That change is a fix, not part of this amendment: it adopts nothing.

Verification for option 2, with fake agents: the candidate is adopted only after its transcript appears; a report naming a third
id drops it; another agent's id is never adopted; a stale or wrong-run token is refused; and a transcript that does not continue
the held one is refused.

### Amendment D, status of the build (2026-12-17)

Option 1 is built in steps (plan and changes in
[2026-12-17-adr-0118-d-option-1-build-plan.md](../reviews/2026-12-17-adr-0118-d-option-1-build-plan.md)).
- **Step 1 (3f0dcca5e).** The manifest's `[resume] fork_args` (engine 41).
- **Step 2 (024137ef6).** The node side. A native resume of a kind with `fork_args` runs under a new id the node chose. The session
  ledger keeps the pair (`fork_session`, `fork_of`). A session never spoken to is resumed from the id it was forked from, and a
  forked session is never started from nothing.
  The look for the forked session's conversation gets 50 ms per tick. From 2026-12-26 a restart whose look ran out waits for the next
  tick's, five of its own or 5 s behind others at most, and only then resumes the agent's own session.
- **Step 3 (0d8af25f0).** The fake agent writes its conversation only at a turn, and node-restart tests cover the fork, the fallback
  and the chain.
- **Step 4.** The claude-code manifest's `fork_args` line, with `min_engine = 41` (manifest version 2026.12.17.1). It ships in 0.3.84,
  after 0.3.83 was installed on every machine: an engine-40 node would otherwise drop the claude-code manifest it gets from the
  registry.
  It was checked live first (the maintainer's OK, 2026-12-17). The setup: Claude Code 2.1.351 through a scratch node of 0.3.83 with
  this manifest, a scratch folder, two short turns on the default model, and everything removed afterwards. What was seen:
  - The first launch ran `--session-id A`.
  - A node restart resumed with `--resume A --fork-session --session-id B`. The ledger then held B with `fork_of` A, and there was
    no mismatch.
  - A second restart with no turn under B resumed A again, under a new id C.
  - A turn under C answered from the first turn's context, and C's transcript held A's records under id C.
  - The next restart resumed C under D, with `fork_of` C.
  - The node log had no refused report.

The new id is recorded after the launch, not before. The node's tick writes the pair about 100 ms after the spawn. A node that ends
in that window has started the forked run without recording it. The holder keeps that run, and the next node takes it up with the
old id held. The run's `SessionStart` came before the take-up, so Amendment B never sees it. Every later report names the new id
and is refused, with the doctor's `session_mismatch` noted. The next resume forks the held id again, so the turns taken under the
unrecorded id leave that agent's conversation. Their transcript stays on disk, and the person can continue it by picking it
(ADR-0154). This was accepted at first (the leader, 2026-12-17). t-10311 closes the window (below).

**t-10311 (2026-12-18): the forked id is written down before the spawn.** Option 1 already said the node "writes the new id into
the ledger before the launch". The tick's pair came after the spawn, so the build left that window open. Now a forked resume or
restart writes the id it chose (`launch_fork`) and the id it forks (`launch_fork_of`) to the session ledger, and flushes it, just
before the spawn, without the supervisor's lock. This is one ledger write per forked launch, of a kind with `fork_args` only.

The id moves nothing by itself:
- the held id and the pair stay as they were;
- it holds only while the session it forks is still the held one;
- the run's own record (the tick's pair) clears it, and so does a failed spawn under it, so the ledger names only ids a process
  was started with.

A node that takes the run up from the holder while the ledger still holds that id binds it to the terminal it took up. The run's
own report, with that run's token, naming that id moves the held id there, with the pair. That is what the earlier node's tick would
have written. This is one more case Amendment B's check accepts: the recorded fork of the held id. It is the node's own id, chosen
for that launch, so no transcript is read and no other check of Amendment B applies. It is no new decision: it keeps Amendment D's
(the leader, 2026-12-18).

The id is still refused when:
- the report names any other id;
- a later run of the agent names it;
- the spawn failed, so no run names it.

The card's first proposal, a transcript proof (the fork's first entry uuid), is not built. It needed an interactive capture and the
maintainer's word.

Not covered:
- a picked conversation's first start, which has no ledger entry before its spawn;
- a ledger from before this change;
- a run the earlier node left running outside the holder, which the next node adopts from its spawn record (t-6465), not takes up.

The next resume still forks the held id for those.

## Amendment E (Accepted): a taken-up run keeps its report token through the holder

Status: Accepted (t-12359). The maintainer said yes to decision 19 option (b) on 2026-12-21: "on a verified take-up the report token
passes holder → node in memory only, never at rest", and accepted this text the same day ("Yes, accept"), the up-front limit below
included. agent-249 reviewed it before.

**What it means for running agents, plainly.** Only an agent started under a holder of the new version keeps its reports through
a later update. A holder is replaced only when no agent runs (ADR-0079), so agents that run today keep today's behaviour until they
are started again under the new holder.

**Why.** Decision 2 (decision 19 (a), t-6784) gives a run taken up from the holder no report token, so its node refuses every report
from it (`agent.report_refused`, reason `disabled`) until its next launch. Every node update is a take-up. On blackview, from 12-17
to 12-21, the Claude Code agents' own reports stopped after a take-up (agent-279's refused live, by hand, on 12-21); their states
came from the screen alone, and `agora agent report` exits 0 on a refusal, so nothing showed it. The same token carries more than
states:
- the hooks' `ask` (ADR-0200 layer 1), so after an update a person can no longer answer a taken-up agent's question from the window;
- the stand and quota reports;
- t-10311's fork binding above, which needs a taken-up run's own report to be taken: its test takes the run up within one
  supervisor, which keeps the launch's token, so a real take-up through the holder never reaches it today.

**Decision.**
1. **The node gives the token to the holder, and only the holder keeps it.** On a holder link of the new version (9), after a start
   the holder made for the node (`Started`, or `Spawned` and `Keep` for a confined start), the node sends `RunToken` (node to holder,
   the next free tag, 22 at writing: `agent`, `pid`, `token`, 32 bytes). The holder keeps it in memory with that agent, bound to the
   process it holds for it (the pid its `Terminal` frame names). It is refused (`BadRequest`, nothing kept) for an agent the holder
   does not hold or a pid that is not that agent's current process, unless it follows a start this same link made for that agent
   (no link can plant a token for another link's run). The first `RunToken` for a pid wins: a second one for the same pid is
   refused, so a confused retry cannot change it. The holder never reads the token out of an environment, so a start that carries
   none (`StartStep`) is covered in the same way.
2. **The holder hands it back only with the terminal it belongs to.** In its answer to `Attach`, for each running agent whose
   current process has a kept token, the holder sends `TerminalToken` (holder to node, the next free tag, 79 at writing: `agent`,
   `pid`, `token`) right before that agent's `Terminal` (69) or, on Windows, `TerminalRef` (74) frame. It sends nothing for an ended
   agent. It forgets the token, overwriting its 32 bytes (best effort), on `Stop` or `Release` of that agent, when that
   agent's process ends or a new `Start` for the same agent comes. It keeps it across `Attach`, so the next take-up gets it again.
3. **The node takes it only on a verified take-up.** The node uses a `TerminalToken` only:
   - on a link where it checked the holder's proof (ADR-0137); the holder's own peer check (the node's lock, or the lock holder's
     direct child named `agora`) still decides who may attach at all;
   - when the next frame is that agent's `Terminal` or `TerminalRef`, naming the same agent and pid;
   - for an agent whose kind gets a token at launch (`[hooks]` or `[status_line]`).
   Then the taken-up terminal gets the token as a launch's terminal does (`with_run_tokens`, the report token only), and each method
   keeps its own gate (a quota report still needs `[status_line]`). Reports, asks, stands and quota reports from that run are taken
   as before the update. A token the node does not take is dropped at once, never kept for later. The last accepted sequence is not
   passed on: the new node starts from the take-up's wall-clock time in microseconds, the hooks' own default sequence, so a report
   made before the take-up is refused as stale. That covers a report still in flight from before the take-up and an `ask` whose
   sequence was taken before it: both are refused, which is fail-soft (the ask's wait ended with the old node, and the tool's dialog
   decides). A clock that steps back across a take-up refuses the run's reports until it passes the floor again; that is accepted,
   and the node logs the first such refusal of a run once, with the reason `stale`, so it is not silent.
4. **Never at rest, never shown.** The token is never written to the ledger, the spawn record, the hooks file, `hold.log`, the
   node log, the doctor or any message to the hub. It lives in the agent's environment (as today), the holder's memory and the
   current node's memory. The spec already keeps the environment out of `hold.log`; the build's tests check that no log line and
   no file under the home holds the token after a start and a take-up. The holder turns nothing off for core dumps today; the
   build makes it not dumpable where the system allows (Linux `PR_SET_DUMPABLE`), so a crash of the holder writes no core with the
   tokens in it.
5. **What stays (a).** Every case where step 3 does not hold keeps today's behaviour, screen detection until the next launch:
   - a holder of version 8 or older; it never learns tokens, so only agents started under a version 9 holder keep theirs, and the
     holder is replaced only when no agent runs (ADR-0079);
   - a node that ends between a start and its `RunToken`: the holder keeps no token for that run;
   - a failed or partial take-up: a link that breaks before an agent's `TerminalToken` and `Terminal` arrive, an `adopt_held` that
     fails (the node drops the token with the terminal), or a pid that differs;
   - a run the earlier node adopted from its spawn record (t-6465), not taken up from the holder;
   - a kind that lost `[hooks]` and `[status_line]` by the time of the take-up (the token is dropped);
   - a node of another user, or one whose lock does not admit it, which never attaches and so never gets a token;
   - a host-mode run (ADR-0190): its host protocol is still not known after a take-up;
   - the open-URL token (ADR-0196), which is not passed.

**Threat model.**
- **Who can get the token.** Only a peer the holder admits (the node) on a link where the node checked the holder's proof. That
  peer is an unconfined process of this user, who can already read the agent's environment (`/proc/<pid>/environ`) and do anything
  the user can (T79). A confined agent cannot reach the `run` folder or the holder's endpoint (T47, ADR-0050). So nobody gets the
  token who could not get it today.
- **What it rides on.** ADR-0137's proof and the holder's peer check, both unchanged, plus the bind to the agent's current process
  on both sides, so a token never moves to another run or another agent.
- **What it changes.** The holder already receives the token in a `Start`'s environment (not in `StartStep`'s) and lets it go once
  the agent runs; it now keeps a long-lived copy of 32 bytes per running agent. The same user's `ptrace` and `/proc` access
  already reaches the agent's own environment, which holds the same token, so no new reader exists. The threat model's row is
  written in the build commit. A report taken after a take-up is a report the earlier node would have taken; decision 6 (only
  the agent's own conversation) and Amendments B to D apply unchanged.

**Not chosen: the node reads the taken-up process's own environment.** It needs no holder step, but it reads another process's
memory in a different way on each system (`/proc/<pid>/environ`, `KERN_PROCARGS2`, the process block on Windows) and not at all
into a confined namespace, and it takes the token from the process the token is meant to prove: a run that rewrote its environment
would choose its own token.

**Not a schema change.** The holder link is private to Agora and versioned in `docs/specs/holder-link.md`, not in `schema/`. Version
9 adds two frames with golden fixtures; versions 1 to 8 stay as they are, and a holder speaks all of them. The version and tag
numbers are the next free ones when it is built (9, 22 and 79 at writing).

**Build order (after acceptance):**
1. The holder link, version 9: the two frames, their fixtures, and the holder's keep, bind and forget rules, with tests.
2. The node: `RunToken` after each start the holder made, and the take-up's check and use (step 3), with tests:
   - a token reaches the taken-up terminal and a report is taken, red first on today's build;
   - a token is refused on a pid mismatch, on a link without proof, and after a partial `Attach`;
   - a version 8 holder attached by a version 9 node sends no new frame and gives the same result as today, red first;
   - a `RunToken` from a link that did not make that start, or a second one for the same pid, is refused.
   Plus the install and start-an-agent guides' sentences (31ca744f0) and agent-249's review of the whole diff before the push.
3. A drill on blackview after the release that ships it, read as content-free counts only: a Claude Code agent started under the
   new (version 9) holder, then a node update, then that agent's reported states and an ADR-0200 ask after it.

agent-249 read this text on 2026-12-21 and backs it with no musts; its notes are folded in above.

### Amendment E, status of the build (2026-12-21)

Steps 1 and 2 are one change: the holder link's version 9 (`docs/specs/holder-link.md`, "Report tokens"), the holder's keep, hand-back
and forget rules with Linux `PR_SET_DUMPABLE`, the node's `RunToken` after each start the holder made, and the take-up's use with the
sequence floor and the once-a-run `stale` log line. The install and start-an-agent guides say which agents keep their reports. Two
points the text above did not settle:
- An `ask` (ADR-0200) carries no sequence, so the floor does not touch it. It also needs the permission hook's binding, which the
  take-up makes afresh (`extras_for` writes a new hooks file for a later restart), while the running tool keeps the one it read at its
  launch; so a taken-up run's question is still refused (`binding`) and its own dialog decides, as before. Passing the binding is
  outside this amendment.
- The token is not given to a host-mode run (ADR-0190): a taken-up run's mode is not known. Changed on 2026-12-22 by
  ADR-0190 Amendment D: the ledger keeps the mode, so the token is given and taken back too.
- The holder turns `PR_SET_DUMPABLE` off right before it keeps its first token, not at its start: a holder with no token keeps
  nothing it did not before, and the holder tests that check its descriptors through `/proc` keep working.

## Amendment F (Proposed): follow a Codex terminal agent to the conversation its person switched to

Status: Proposed (t-16181, 2026-12-28). Nothing of it is built. It waits for the maintainer's decision.

What was seen. On AERO a Codex agent's program (codex-cli 0.180.0) began a new conversation in the same terminal on 2026-12-26 at
16:15Z. Amendment B follows such a switch for Claude Code only (`format = "claude_settings_json"`, a kind whose id the node chooses), so
decision 6 has refused every report of that run since. The agent no longer stands by at the end of a turn: 3 of 3 turns before the
switch, none of 10 after it. Its messages reach it only by the typed line, and starting it again opens the conversation it left.

What Codex offers, read from its public source at the tag of 0.180.0 and from
[the capture of 0.172.0](../reviews/2026-12-04-codex-hooks-real-login.md): a `SessionStart` hook whose input carries `session_id`, `cwd`
and `source` (`startup`, `resume`, `clear`, `compact`, `fork`). The capture saw only `startup`, and saw it at the first prompt of the
conversation, not when it was opened. Which `source` a conversation begun with `/new`, `/clear`, `/resume` or `/fork` names is not
captured.

Proposed amendment to decision 6

1. The shipped Codex manifest gains one `SessionStart` entry (state idle), with the arguments Claude Code's has.
2. A node may adopt a different id from its primary Codex terminal when that hook reports a source the capture shows for a person's
   switch. Every check of Amendments B and C holds: the current run's token, a sequence newer than the last one taken, a report from the
   tracked terminal's own hook (on Unix its direct child, on Windows within four parent hops with exactly the command the node
   installed), the run's folder, a valid id, no other agent holding it, and the ownership check and the update made together. An
   event name or a source supplied by the reporter proves nothing about its origin.
3. The new conversation's file must exist in the run's account and name the run's folder, also for `clear`: Codex runs the hook at the
   first prompt, when the file should be there. Without it the held id stays, and the next reports are refused as today.
4. A child, a subagent, `codex exec` in a tool call and Codex's own title request never move the id. `startup` never does either: a
   nested Codex says it too.
5. The previous id goes to the node's owner-only audit, as for Claude Code. The person finds the conversation left under Continue one.
6. Claude Code's path is unchanged.

What goes wrong when the id is false or late

- **False.** A process of the same account that holds the run's token and shows matching process metadata can name another conversation
  of the same folder (T150, as for Claude Code). The next resume then opens that one, and its reports are taken as the agent's. It
  gains no approval and no right: those are bound to the run and to the person's signature, not to this id. It cannot name one another
  agent holds. The audit keeps the id it replaced. A confined agent reaches the sessions folder no further than today.
- **Late.** The hook runs at the first prompt of the new conversation. Until then the held id is the old one, and a restart in between
  resumes that. If Codex starts the hooks of that first prompt together, `UserPromptSubmit` may arrive before the id moved and is
  refused once: the screen gives the state for that moment, and later reports are taken.
- **Never.** If the hook does not run (not reviewed, an older Codex), all stays as it is today, and `agora doctor` names the agent.

Cost. A new hook entry changes Codex's list of hooks, so Codex asks the person once more on each machine to review them. Until they do, a
new agent waits at that question. Agora does not answer it for them.

Alternatives considered

- *Adopt the id of any report of the run.* A nested `codex exec` inherits the token and would take the agent's conversation: refused in
  decision 6 and Amendment B for the same reason.
- *Follow the newest conversation file of the folder.* No hook and no review, but two agents in one folder, or a person's own Codex there,
  would be mixed up.
- *Say it only.* The doctor's note tells the person what it costs and how to continue the new conversation. It is built with t-16181
  whatever is decided here, and it asks for a stop and a new start.

Before it is built

- Capture with a login, which needs the maintainer's word: `/new`, `/clear`, `/resume` and `/fork` in one terminal, on Linux, macOS and
  Windows: the source, the moment, whether the file exists by then, and the process chain of the hook on Windows. Event names, sources
  and yes or no only.
- Then, with fake agents: each source taken; a nested and a one-shot Codex, a stale and a wrong run's token, a session another agent
  holds, a missing file and another folder refused; and Claude Code's tests unchanged.

## Amendment G (Proposed): Claude Code's reports of a turn without starting a program

Status: Proposed (t-19338, 2027-01-01). Nothing of it is built. It waits for the maintainer's decision.

### Problem

Claude Code runs Agora's report command before and after every tool call and waits for it. On Windows that took 118 ms each time at the
median (200 runs, 2027-01-01). Started without the shell (`[hooks] windows_direct`) it is 70 ms, still the start of a program for one short
message. On Linux it took about 3 ms and on a Mac about 6 ms. The run already has a process of ours beside it: `agora mesh stdio`.

Recommendation: not now. `windows_direct` comes first and adds no new road. Then this is measured, and built only if the remaining wait
is felt.

### Proposed, if it is built

1. For Claude Code 2.1.354 or later, the hooks of `UserPromptSubmit`, `PreToolUse`, `PostToolUse` and `Stop` are of type `mcp_tool`, each
   with a `timeout` of 2 s and `onFailure: "continue"`. An older or unknown version keeps the commands.
2. `agora mesh stdio` answers the one tool they call itself. It is not in the server's list. It sends the report as `agora agent report`
   does: `agora/report_state`, on a connection of its own, with the run's token from its own environment. The node gets no new tool, and
   refuses a report without the token and the tool's name from anywhere, as today. If Claude Code does not hand that variable on, the
   node puts the token where only that server reads it, never into the hook's input or the settings file.
3. The hook's input is the event, the tool's name, the call's id, the session's id and, at `Stop`, `stop_hook_active`. There, anything
   but a plain "false" counts as active, so a turn is never held twice for the same items (ADR-0175).
4. The same event told twice gets the first answer again and changes nothing: known by its call id, for `UserPromptSubmit` and `Stop` by
   another mark of the turn. A call's report from before the last `Stop` is dropped, if the capture
   shows how to tell it from a first report that comes late (a helper's call that began before `Stop` and ended after it). Today's `seq` does not do this, since it is the time
   at which the report is made.
5. A report never waits behind another mesh call, nor behind the bridge's first wait for a node (20 s).
6. `SessionStart` (this type is not available there, and Amendment C knows it by its command), the permission prompt's ask and the stand
   stay commands. An answer to `Stop` carries no added context: that makes the model go on.

### Paths of a tool call (ADR-0217)

A hook of this type hands on fixed fields. For a file tool that is one path; for a shell tool it is the whole command, which can hold
secrets. So for the tools ADR-0217 lists, the bridge would get the path or the command, take the names out and forget the rest. Neither
the command nor the input goes to the node, a log, the audit or an error text. A report over 4 KiB is refused whole, so paths too many or
too long are left out, never the state. Until this has been seen to work, ADR-0217 uses the command; it does not wait for this amendment.

### If the model could call the tool

Claude Code 2.1.358 refuses it. That is its behaviour and not our guard. From the bridge such a call looks the same, so it may do no more
than the run can do today with its own token: say a false state of itself. Its answer holds nothing the run may not read. It gains no
approval and no right.

### What was seen (Claude Code 2.1.358 on Windows, no account, a fake endpoint and a small stdio server)

- The hook reached a tool that is not in the server's list. The model did not get that tool; a call of it by name was answered "No such
  tool available" and did not reach the server.
- Added context reached the model from `UserPromptSubmit`, `PreToolUse` and `PostToolUse`. A refusal before a tool call worked too; nothing
  here asks for one.
- A server that hangs held the agent for the whole `timeout` at every event: 5 s when 5 was set; with none set, 30 s at the prompt, and
  more than 77 s before the tool call, where the run was ended.
- By its changelog, Claude Code changed how these hooks fail in 2.1.353 and again in 2.1.354, where a hook may run twice.

### Alternatives considered

- *`windows_direct` alone.* Recommended first, see above.
- *The node's endpoint takes the tool.* A process that reaches the socket but cannot read the run's environment could then report.
- *Type `http`.* The node would need a listener on the machine and a secret in the settings file.

### Before it is built

- Seen by a capture: whether the server gets the run's variables; a `Stop` answer that blocks; what marks a turn at `UserPromptSubmit` and
  `Stop`; a path with a quote, a line break and a letter outside ASCII; the session id in a subagent and after `/clear`; a server that
  dies in a turn; the 2 s ending the bridge's first wait; a confined run; Linux and macOS; the time it takes.
- With fake agents: a report told twice, a late one, one of another session, one without the token, the tool's name sent to the endpoint,
  the tool called as an ordinary one, and a version without this type.
