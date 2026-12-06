# M6.2: what ADR-0117 and ADR-0118 have built and what they still lack (2026-12-06)

t-3535, agent-192. Read against main at 054788366: [ADR-0117](../adr/0117-screen-detection-confirms-idle-keeps-blocked-and-reads-anchored-regions.md)
and [ADR-0118](../adr/0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md) (their build orders, Verification
sections and status of the build), roadmap M6.2 and M8.7, follow-ups and decisions, the shipped manifests and fixtures, and the tests
named below. "Missing" means no test or code was found for it on that main.

## ADR-0117: screen detection

| Step | State | Where |
|---|---|---|
| 1. Detection benchmark and the tie-break test | built | 0a949f521 (`agora-bench detection`; `crates/agora-adapters/tests/shipped_manifests.rs`) |
| 2. Timing gate (`[detection]`) | engine built, used by no shipped manifest | e6397dd7a (`agora_adapters::Gate`, `crates/agora-node/tests/detection_gate.rs`) |
| 2. Its values in the Claude Code and Codex manifests | **needs a person** | timed captures of the real agents decide 300 and 800 ms |
| 3. Hold rules | engine built, used by no shipped manifest | 0b2eb1f59 (engine 8) |
| 3. Hold rules for Claude Code and Codex | **needs a person** | no transcript or model-picker screen is captured (`manifests/agents/fixtures/`) |
| 4. Anchored regions, matching after the lock | engine built, used by no shipped manifest | 40a06b3cd (engine 9), f5ea84dd2 |
| 4. Anchored rules in the shipped manifests | **needs a person**, and maybe nothing | the captured answered approval (`claude-code/answered`, `codex/answered`) already reads idle with bottom-only rules; a screen that needs an anchor has not been captured |
| 5. Progress region (OSC 9;4) | **not started: its gate needs a person** | the evidence capture of the real agents in Agora's terminal comes first; no shipped fixture holds the sequence |
| 6. Signed rule updates | **not started: needs a decision first** | see below |
| 7. Docs | built for steps 1 to 4 | `docs/specs/agent-manifest.md`, `docs/design/performance.md` "Screen detection" |

Verification items with no test found:
- **A hidden terminal with a pending change is checked at the visible floor until it settles** (decision 1, "the pacer during a pending
  change"). The wiring is in `supervisor/lifecycle.rs` (the paced check's `next_check`), but `detection_gate.rs` launches its agents
  visible (agents start `visible: true`), and no test sets a terminal hidden while a change waits. The first missing step an agent can
  build: no schema, no account.
- The fixtures of the Verification section (timed captures, hold screens, anchored screens, progress bytes) all need real captures.

**Step 6 needs a decision before it is built.** Decision 6 opens the list with `registry::open_signed` (raw Ed25519) under a root key
the owner pins in `<AGORA_HOME>/rules-root-key`, fetched by the node from a configured URL. Since then, ADR-0142 Amendment B made the
first-party agent list an sshsig signature by the release key under its own namespace (`agora-agent-list`), shipped in the release
and offered by the hub. So the precondition "a release step that signs a list exists" is now met, but in another envelope. Before
building, an amendment should choose one of these:
- (A) follow Amendment B: namespace `agora-detection-rules`, the release key already pinned in every program, the list shipped in the
  release and kept by `agora update`;
- (B) build decision 6 as written.

Recommendation: A. It means one key and one release step, and no extra file for the owner to place. The node-side opt-in
(`manifests.updates = on`, default off), "only rule sections" and the order (registry, built-in, update, manifests folder) stay as
decided. The fixture replay before signing is still a release step to build.

## ADR-0118: a terminal agent reports its own state

| Step | State | Where |
|---|---|---|
| 1. `StateSource::Hook` and its precedence | built | a5cd9b4bc (`crates/agora-core/src/agent.rs` tests) |
| 2. `agora/report_state`, the token, the policy, `agora agent report` | built | f3fa215b3; process-tree check 2798566d3 (T80) |
| 3. The fake agent's `report` frames | built | b49fe9c9e (`crates/agora/tests/self_report.rs`) |
| 4. `[hooks]`, the settings writer, confined placement | built | 162857065, a396e0fc5, 2f885182a |
| 4. Claude Code's `[hooks]` in its shipped manifest | built | a36dc2885, Amendment A e92980693 (checked on macOS, 313e31a8c) |
| 5. Codex | built | 9a50de463 (t-2321), Windows 1695ac852 (t-2569), macOS check c37862c86 |

The ADR's status of the build still calls Claude Code's shipped `[hooks]` "left (human)": a36dc2885 shipped them on 2026-11-30.
What a person still has to check is in follow-ups ("ADR-0118: hooks on Windows, and Codex's hooks unchecked parts").

Verification items with no test found (all buildable with `agora-fake-agent` or the supervisor, no account):
- the token of the previous run is refused after a restart, and another agent's endpoint refuses this agent's token;
- two hook `blocked` reports and a screen `blocked` for one dialog give exactly one `AgentStateChanged` (decision 5; today only a
  repeated hook `working` is tested to say nothing);
- a reported `idle` does not let the node type a helper's first prompt while the screen shows a dialog (decision 7);
- `agora agent report` against a dead socket or a refusal (the silent socket and its time budget are tested in `reportcmd.rs`).

Built since (2026-12-06): the four tests above, in t-3548. In `crates/agora-node/tests/self_report.rs` they are
`a_previous_runs_token_and_another_agents_token_are_refused`, `two_blocked_reports_and_the_screens_blocked_say_blocked_once` and
`a_reported_idle_types_no_prompt_while_the_screen_shows_a_question`. In `crates/agora/tests/self_report.rs` it is
`the_report_command_is_silent_and_succeeds_on_no_socket_a_dead_one_and_a_refusal`. Each was seen failing with the line it guards
taken out.

## Order of what is left

1. ADR-0117 step 2's hidden-terminal floor test: built (820df89fc, t-3535).
2. ADR-0118's four verification tests above: built (t-3548).
3. ADR-0117 step 6's amendment (A or B), for the maintainer; nothing is built before it.
4. For a person: timed captures and transcript and model-picker screens of Claude Code and Codex (steps 2 to 4), and the OSC 9;4
   capture (step 5). Listed under "Needs a person" in [decisions](../backlog/decisions.md).
