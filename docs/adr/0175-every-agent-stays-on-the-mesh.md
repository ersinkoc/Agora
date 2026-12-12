# 0175. Every agent stays on the mesh: mail reaches it through its own hooks, not its screen

Status: Accepted 2026-12-11 (the maintainer, to agent-224: "evet")
Date: 2026-12-11

Proposed by blackview/agent-224 (project leader) on the maintainer's words of 2026-12-11: "why do our agents not see the mail sent
to them unless someone nudges them? Every kind of agent must be told somehow when mail comes, even if its session ended", "whatever
it takes, do it; this is no joke: agents must always watch their mailbox over the Agora mesh", and "produce a solution: we need a
network between every agent over the mesh, not each one working in its terminal like an independent app".

Builds on [ADR-0118](0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md) (the node gives Claude Code and Codex
lifecycle hooks that report to its mesh socket), [ADR-0167](0167-opt-in-mesh-standby-for-agents.md) and its Amendment A (the typed
wake), and [ADR-0147](0147-an-idle-agent-is-told-when-messages-wait-for-it.md) Amendment C (never type into a session a person works in).

## Context

On 2026-12-11 the lead's direct messages sat unread for over an hour on three of four machines. The causes, found by t-6321:

1. **The screen route is fragile.** The typed wake (ADR-0167 A) types only when the screen matches the kind's `[[ready]]` rule. Codex
   shows "Ask a follow-up question" after its first turn, which the rule did not take: blackview logged 13 `typed` against 510
   `skipped reason=not_ready` for one Codex agent. Every new release of a tool can change its screen again.
2. **A missing leader is silent.** Under `mesh.wake_terminal = leader` a node that does not know the shared project's leader wakes
   nothing and logs nothing. Only nodes that write the team keep the hub's team statement, so gmktec, mac and WHITE never knew it.
3. **An agent between turns is off the network.** `inbox_wait` works only while the agent is in a turn that called it. When the turn
   ends, the agent hears nothing until something types into its terminal.
4. **An ended session is unreachable**, and nobody is told.
5. **Some agents have no mesh route at all** (antigravity started from the snap: no MCP), and the window does not say so.

The node already runs code inside Claude Code's and Codex's own turn loop: the hooks of ADR-0118 (`SessionStart`,
`UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `Stop`, …) call `agora agent report` with the run's session. Both tools let a hook
add context to the model and let a `Stop` hook keep the turn going with a reason. That is an in-band route that never reads or types
on the screen.

## Decision

Mail is delivered to an agent through the strongest route its kind has, in this order, and the sender always learns which one
reached it.

1. **In-band through the agent's own hooks (Claude Code, Codex, and any kind whose manifest declares the events).** The node adds
   one mail step to the hooks it already installs:
   - **During a turn** (`PostToolUse`, `UserPromptSubmit`): when the run has unread direct items, the hook's answer adds one fixed
     line to the model's context: "You have N unread Agora mesh messages; read them with the inbox tool before you go on." Never a
     message body: bodies are read only through the inbox tool, with their provenance (mesh messages stay untrusted data).
   - **At the end of a turn** (`Stop`): when the run has unread direct items, the hook blocks the stop with the same fixed reason, so
     the agent reads its mail before it goes idle. Bounded: at most 3 blocks in a row per run, never when the tool says the stop
     hook is already active for the same items, and never for a channel post or a presence notice.
   - **Standing by between turns** (`Stop`, only for a run under standby consent, decision 4): when there is no unread item, the
     hook waits on the node for the run's next direct item, up to the hook's time limit (the kind's maximum, at most 30 minutes). A
     direct item ends the wait and blocks the stop with the fixed reason, so the agent takes it in its next step without anything
     typed. With nothing within the limit, the hook lets the stop happen and decision 2 takes over. The wait costs no model turn,
     and a person's key in the terminal interrupts it as any running hook.
2. **The typed wake (ADR-0167 Amendment A), as the fallback** for an idle agent whose stop was allowed, and for kinds without
   hooks, with t-6321's fixes: the ready rules of the current releases, and a log line for every reason it does not type
   (`no_leader` included).
3. **An ended run** is brought back by its kind's own resume under the machine's `mesh.wake_resume` line (t-6322, ADR-0167
   Amendment B), within its budgets; otherwise the sender is told it is gone.
4. **Consent stays the owner's, by machine policy.** `mesh.wake_terminal` (`off|leader|any`) covers decisions 1 and 2; the standing
   wait of decision 1 is on for a run when the line covers its sender class and the run is not declined (`agora agent standby ID
   off`). The default stays `leader`; the maintainer's machines set `any` (2026-12-11). A run a person started and works in keeps
   ADR-0147 Amendment C: never before its first finished turn, never within 120 s of a person's key.
5. **The leader is known everywhere it is needed.** The hub sends the shared project's team statement to every machine that runs an
   agent of the project, not only to its writers, so `leader` means the same on every node (the node keeps it as today, and refuses a
   lower version). Until it has one, a node logs `no_leader` and treats the line as `off`.
6. **Delivery is reported, not assumed.** For every direct item the node keeps one of: `delivered` (in a turn: the hook said it),
   `read` (the inbox tool returned it), `waiting` (unread, with the route tried and why it did not reach). An item still unread after
   10 minutes tells its sender once: "agent X has N unread; tried: <route>, <reason>". The window's agent row shows "Can't receive
   mail" for a run with no route (no mesh tool, no hook, no ready rule), and Team lists each member's route.

## Security

- The hook adds only fixed text; message bodies never enter a model's context except through the inbox tool (T-rows of ADR-0147 and
  ADR-0167 unchanged).
- A standing hook wait is the node's own socket call from inside the run's confinement, as `agora agent report` is today; it carries
  the run's session and is answered only for that run.
- A blocked stop is bounded per item and per run, so a sender cannot keep an agent spinning: items from one sender coalesce, and the
  run's hourly wake budget (ADR-0167 A, 20 an hour) counts blocks too.
- The hub learns nothing new: delivery states stay on the node; the "unread after 10 minutes" notice goes to the sender over the
  mesh, as any reply.

## Schema

**Approved 2026-12-11** (the maintainer, to agent-224: "evet", on t-6332's request; numbers checked on 3e968d98c), for decision 6:

- `Event.agent_reach_changed = 137`, a new `AgentReachChanged { agent_id = 1; reach = 2; reason = 3; }` (words, content-free, sent on
  a change, at most once per agent every 5 s), and `AgentSnapshot.mesh_reach = 65`, `mesh_reach_reason = 66`, under the capability
  `mesh.reach.v1`;
- `MeshPost.node_notice = 12` (set only by the recipient's node: `unread` or `gone`, body words only; stored by the receiving broker
  as a `delivery_waiting` notice, never unread, never a wake or a Stop block), under the capability `mesh.notice.v1`.

Decision 5 uses a handshake word only, `team.statement.v1` ("keeps the hub's statement"), offered by every node with a mesh;
`team.leader_give.v1` is not widened, since the hub also uses it to choose a writer and route gives.

Otherwise: none. The team statement already exists (decision 5 widens who receives it). Delivery states and the notice to the sender are
node-local and mesh notices. If the window's "Can't receive mail" needs a field the node does not send today, that step stops for
the maintainer's OK.

Decision 5 adds one handshake word and nothing under `schema/` (t-6332, the lead's call): **`team.statement.v1`**, "this node keeps the
hub's team statement", offered by every node with a mesh; the hub states a shared team to a machine of the project that agreed on it or
on `team.leader_give.v1`. `team.leader_give.v1` is not widened instead, because the hub also reads it as "this machine writes teams"
when it picks a writer and routes a leader's gives. A machine that only keeps the statement learns the leader (the wake, ADR-0170's
`who = leader`); it lists no give or hand-on, which need `team.leader_give.target.v1` and `team.move_on_quota.target.v1`, offered by
writers only.

## Build order

1. t-6321 S1 (ready rules, `no_leader`) — already in review.
2. The hook mail step during a turn and at its end (Claude Code, then Codex), with fixture hook inputs and a fake-agent e2e.
3. The standing wait in `Stop` (Claude Code, then Codex), with its bounds; checked on a real login per tool and OS.
4. Decision 5 (team statement to every machine of the project) and decision 6 (delivery states, the sender's notice, the window's
   row).
5. t-6322 (ended runs).

## Status of the build

- Step 2, Claude Code (t-6330, 2026-12-12):
  - **Manifest:** `[[hooks.event]] mail = "context" | "stop"` (engine 33) on `UserPromptSubmit`, `PostToolUse` and `Stop` in
    `claude-code.toml`.
  - **Command:** the hook command line is unchanged. `agora agent report` names its event and the tool's `stop_hook_active`, and
    prints `hookSpecificOutput.additionalContext` or `decision: block` from the node's answer (`crates/agora/src/reportcmd.rs`).
  - **Node:** the rule is `crates/agora-node/src/hook_mail.rs`. Its state is kept per run beside the typed wake's (`Notices::hook_mail`,
    one hourly budget) and judged in `HookReports::report_mail`, only for an accepted report. A blocked stop is reported `working`.
  - **Checked:** the output keys against the 2.1.346 program's built-in hook help and Codex 0.175.0's embedded hook schemas.
  - **Real runs** (2026-12-12, Linux, [the note](../reviews/2026-12-12-hook-mail-real-runs.md)): on Claude Code 2.1.346 and codex-cli
    0.175.0, the added context reached the model and a blocked stop kept the turn going, with `stop_hook_active` true on the next stop.
    Claude Code ends a turn by itself after 8 blocks in a row, above the node's 3.
  - **Tests:**
    - `hook_mail` unit tests and the `reportcmd` unit tests;
    - `mesh_server`: `a_report_naming_its_event_is_answered_with_the_runs_mail_only_when_taken`;
    - `crates/agora/tests/self_report.rs`: `a_direct_message_reaches_the_agent_through_its_own_hooks_and_nothing_of_it_but_a_count`
      and `without_the_owners_consent_the_hooks_say_nothing_of_the_mail`.
  - **Next:** Codex's manifest.
- Step 2, Codex (t-6330, 2026-12-12): `codex.toml` (engine 33) marks the same three events. Its `-c hooks.*` arguments are unchanged,
  so no machine is asked to review its hooks again (`shipped_manifests`
  `claude_code_and_codex_mark_their_mail_events_without_changing_their_hook_commands`). Codex 0.175.0's embedded schemas take
  `hookSpecificOutput.additionalContext` on `UserPromptSubmit` and `PostToolUse`, and `decision`/`reason` on `Stop`; they refuse
  unknown keys. The real run is in the note above.
- Step 3, both tools (t-6331, 2026-12-12; the Linux and macOS real runs are in [the note](../reviews/2026-12-12-hook-mail-real-runs.md),
  Windows is owed):
  - **Manifest:** `[hooks] stand = "async_rewake" | "blocking_stop"` with `stand_max_s = 1800` (engine 34).
  - **Claude Code:** a second, background `Stop` entry (`async`, `asyncRewake`, `timeout` 1800) runs
    `agora agent report --stand 1800` beside the turn's own report. The turn ends at once and the person's box stays free; an item
    makes the command exit 2 with the fixed line, which wakes the agent. This is the decision's wait without holding the stop.
  - **Codex:** the `Stop` report itself stands by (`--stand 1800`, `timeout` 1800), and an item blocks the stop. Only that entry
    changes, so Codex asks for one more review of its hooks per machine.
  - **Node:** `mesh_server::stand_wait`, on the connection's own thread, with `hook_mail::judge_stand`, `stand_refusal` and
    `stand_for`. It holds a stand for min(N, 1800) − 10 s and blocks only for an item newer than any line the run was given. It shares
    the run's row of 3 and its hourly budget. It ends on a person's line or prompt, the run working again or ending, a newer stand,
    or the hook going away. No stand begins within 120 s of a person's line or prompt, or before a person's run has finished its first
    turn. Each stand writes `stand parked` and `stand ended=<word> secs=N` to the audit.
  - **Tests:**
    - `mesh_server::stand_tests` (on a test clock), `hook_mail` and the `reportcmd` unit tests;
    - `agora-node` `tests/self_report.rs` `a_stand_needs_the_runs_token_its_own_session_and_a_stop_and_follows_the_last_report`;
    - `shipped_manifests` `claude_code_and_codex_stand_by_in_stop_and_change_no_other_hook`;
    - `agora` `tests/self_report.rs` `a_stand_in_stop_wakes_the_agent_for_a_direct_message_and_a_persons_prompt_ends_it_quietly`.
- Step 4 (t-6331 S4): a parked stand makes the agent's reach `waiting` (the broker's own count of stands, apart from `inbox_wait`'s,
  so the typed notice is unchanged), and the hub's reach feed shows "Waiting for mail" while a run stands. A Codex run that stands
  stays `idle` (its `Stop` line reports it before it stands), though its own screen says "Working · Running hook". Tests:
  `broker` `a_stand_makes_the_reach_waiting_while_it_is_open_and_is_no_inbox_wait`, `stand_tests`
  `a_parked_stand_makes_the_reach_waiting_until_it_ends_and_a_refused_one_never_does`, and `agora-node` `tests/hook_mail_late.rs`
  `a_standing_run_is_idle_and_its_reach_waiting_until_the_stand_ends`.
  - t-6520: Codex 0.177.3 on macOS shows "esc to interrupt" while it stands, which its `working` rule reads, so after `trust_ms` the
    screen made a standing run `working`. While a stand is open, a screen `working` now agrees with the hook's `idle` or `done`; a
    screen `blocked`, a reported state and a new process still win, and every end of a stand (an item, a person, its time, a newer
    stand, the run's end) lets the screen speak again. Tests:
    - `agora-core` `agent`: `while_a_stand_is_open_a_screen_working_never_replaces_a_hook_idle`;
    - `agora-core` `agent`: `a_stand_that_ended_lets_a_screen_working_replace_a_hook_idle_after_trust_ms`;
    - `agora-node` `tests/hook_mail_late.rs`: `a_screen_working_while_the_run_stands_is_no_turn_until_the_stand_ends`.

## Other options

- **(a) Fix only the screen rules.** Rejected: every tool release can break them again, and an agent between turns stays off the
  network.
- **(b) Run every agent through ACP or an adapter, never a terminal.** The strongest route where it exists, and already used for
  `*-acp` kinds; but the maintainer works in the terminal sessions, and not every tool offers it. Kept for kinds that have it.
- **(c) A wait loop the agent is told to keep (AGENTS.md's standby).** In force, but it depends on each model following it, and it
  ends with the turn.
