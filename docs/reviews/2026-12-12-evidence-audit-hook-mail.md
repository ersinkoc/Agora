# Evidence audit: mail through the agents' own hooks (t-6382)

Date: 2026-12-12. Baseline: `b415cec0a` (main, frozen for 0.3.69). Machine: blackview, Linux x86_64. The auditor (agent-235) wrote
the feature (t-6330). So the first hunt was done by a fresh, read-only reader with no context from the author, and every candidate it
named was then reproduced on the baseline before it counted.

## Scope

ADR-0175 decision 1, as built by t-6330 (`f69336589`, `9080de10e`), read against the ADR, `docs/specs/mesh-tools.md` and threat-model
row T80:

- the hook command (`crates/agora/src/reportcmd.rs`: `run`, `line`, `mail_output`, `stop_hook_active`, `read_input`);
- the node's answer (`agora-node::mesh_server::report_reply`, `mail_ask`), its judge (`daemon::HookReports::report_mail`, `mail_seen`,
  `Supervisor::hook_mail_facts`) and the rule (`agora-node::hook_mail`, `Notices::hook_mail`);
- the manifest key (`agora-adapters::manifest`, `HookEvent.mail`) and the shipped Claude Code and Codex manifests;
- the broker's direct counts the rule reads (`agora-mesh::broker`, `Unread::direct`, `unread_direct_from`), an extension the lead
  agreed for F2631.

## Method

Finding numbers F2630 and F2631 are this audit's. Each finding has a proof that fails on the baseline with a control that passes, run
twice before any change. Its regression test was seen failing before the fix and passing after, three runs in a row, and the
unchanged proof prints `PROBLEM NOT REPRODUCED` after the fix. The work was done in an export of the baseline with its own target
folder. No real agent or account was used: the proofs drive the real `agora` binary against a fake socket, and the broker through its
public API.

The focus, from the lead: sender text reaching a hook's output; a forged or cross-run report getting a verdict; the block bounds; the
budget the hook shares with the typed wake; and a Codex vs Claude Code output mix-up.

## Findings

### F2630: a hook input that does not parse loses `stop_hook_active` (Medium, input handling)

- **Where:** `crates/agora/src/reportcmd.rs`, `stop_hook_active`. It parsed the whole input as one JSON value, and the command reads
  at most 64 KiB (`MAX_INPUT`, ADR-0118 decision 8).
- **Contract:** ADR-0175 decision 1, the stop is "never [blocked] when the tool says the stop hook is already active for the same
  items"; `docs/specs/mesh-tools.md` ("when the hook's input says so, `"stop_hook_active": true`").
- **Reachability:** Codex 0.175's Stop input carries `last_assistant_message`, the agent's whole last reply. The `stop_hook_active`
  key comes before it, but a reply over 64 KiB cuts the JSON, so it no longer parses. The report then said nothing of the active
  stop hook, and the node blocked the same items again, up to 3 times in a row instead of once. The session id is lost the same way;
  a report without one is taken as the agent's own (ADR-0118 decision 6), which is unchanged.
- **Proof:** `crates/agora/tests/evidence_f1_stop_hook_active.rs`, run as
  `cargo test -p agora --test evidence_f1_stop_hook_active -- --nocapture`. The real binary sent
  `{"event":"Stop","seq":…,"state":"idle","token":"tok"}` for a 70 KiB reply with `stop_hook_active: true`, against a control of 100
  bytes that sent it.
- **Fix:** an input that does not parse is taken as active: the safe side. The node then never blocks the same items twice, and a
  first block for newer items still happens.
- **Regression test:** `reportcmd::tests::t6382_f1_a_cut_or_unreadable_hook_input_never_says_the_stop_hook_is_inactive`. It covers a
  cut input either way, and a whole input's own word (true and false).

### F2631: a hub's copy of a channel post counts as direct mail (Medium, bug)

- **Where:** `crates/agora-mesh/src/broker.rs`, `Mesh::unread` (`Unread::direct`) and `Mesh::unread_direct_from`. They told a direct
  item only by `!to.starts_with('#')`.
- **Contract:**
  - `docs/specs/mesh-tools.md` ("N direct items wait for the run (never a channel post or a presence notice)");
  - ADR-0175 decision 1 ("never for a channel post");
  - `Unread::direct` ("the ones addressed to the agent itself (not to a `#channel`)");
  - ADR-0167, a channel post wakes nothing.
- **Reachability:** on a shared project the hub fans an agent's `#chan` post, and a person's Team chat post to everyone, out as one
  `MeshPost` per recipient. The receiving broker files each copy with the recipient as its `to`. So every channel post counted as
  mail addressed to each agent.
  - Under the default `mesh.wake_terminal = leader`, every broadcast from the project's leader added the line to every covered run's
    turn and blocked its stop, up to 3 times and out of its 20-an-hour budget.
  - It also fed the typed wake (ADR-0167 Amendment A), which reads the same counts.
  - No content reached any output; only the count was wrong.
- **Proof:** `crates/agora-mesh/tests/evidence_f2_channel_copy.rs`, run as
  `cargo test -p agora-mesh --test evidence_f2_channel_copy -- --nocapture`. A `#dev` copy and a Team chat post gave `direct 2`, and 1
  from the sender, where both should be 0. The control was a direct post from the same machine, with no post id, counted as direct.
- **Fix:** an item that carries the hub's post id is not direct (`is_direct`). The hub sets `MeshPost.post_id` on a channel post's
  copies only (`agora-hub::board::new_post_id`; `hub/team_chat.rs`: "a direct post has no post id").
- **Regression test:** `broker::tests::t6382_f2_a_channel_copy_from_the_hub_is_not_direct_mail`. It covers both copies, the sender
  filter, and a direct post from the same sender that still counts.
- **Residual:** a hub too old to send post ids (before ADR-0147 Amendment B) still makes its copies look direct.

## Candidates not proved this round

- **A verdict is kept when the hook never got it.** Proved and fixed in round 2 as F2632 (below).
- **The mail work runs before the token check** (Low). `mail_seen` and the trial run of the rule run before `report_hook` judges the
  token. Only a process inside the agent's own tree gets there (`check_inside` runs first). The trial keeps nothing, and a refused
  report gets no mail, so there is nothing to prove.
- **The trial and the kept answer can differ.** If a typed wake takes the last budget slot between them, the stop is reported
  `working` but is let through; the screen corrects it after `trust_ms`. Low; no proof.
- **The manifest lets `mail` sit on any event** (`stop` on a tool event, `context` on `Stop`), which would print an output the tool may
  refuse. The shipped manifests are right (`shipped_manifests`). This is hardening, not a broken contract.

## Round 2 (t-6388)

Baseline: `9f2d261e3`. The candidate round 1 left: a verdict kept that the hook never received.

### F2632: a verdict is kept after the hook gave up (Medium, lifecycle)

- **Where:** `agora-node::daemon::HookReports::report_mail`. It judged, kept and gave the rule's answer however long the report had taken.
- **Contract:**
  - ADR-0175 decision 1: the stop is blocked through the hook's answer;
  - decision 2: the typed wake is the fallback for an idle agent whose stop was allowed;
  - decision 6: `delivered` means "the hook said it";
  - `docs/specs/mesh-tools.md`: the command "always exits 0 within 2 s".
- **Reachability:** `agora agent report` waits 2 s in all. A node held up longer answers into a closed connection, but kept the
  verdict anyway. Two things hold a node up that long: a launch holding the supervisor, and `check_inside` waiting up to 2 s for a
  starting agent. The kept verdict then:
  - counted a block (the 3-in-a-row row, the hourly budget) for a stop that went through;
  - reported the run `working`;
  - set `told`, which keeps the typed wake from those items until a newer one comes, so the agent sits idle with its mail unread.
  - The same goes for a context line: it is held back for those items.
- **Proof:** `crates/agora-node/tests/evidence_t6388_late_verdict.rs`, a real in-process node with a terminal agent whose shell sends
  its Stop reports with the fake agent's `--send-report` (from inside its tree).
  - The control: a waiting message, answered at once with a block, kept once.
  - Then a newer message, with the test holding the supervisor for 3 s while the stop is reported: answered after 3.1 s with
    `mail: block`, and a second `hook_block` in the audit.
  - Twice, `PROBLEM CONFIRMED`.
- **Fix:** a verdict is judged, kept and given only within `hook_mail::ANSWER_WITHIN` (1 s) of the report's arrival. The command
  waits 2 s and spends at most 1 s of it reading its input before it sends, so within that second it still waits. A later answer
  carries no mail, keeps nothing, and reports the hook's own state.
  - The time counts from the start of the connection (`MailAsk::arrived`, set in `mesh_server::connection::serve`), not from the
    judge. The connection's session waits on the supervisor (`bind_github_reporting_run`) before it reads the line. A first fix
    timed from `report_mail` missed exactly that hold: the regression test stayed red.
- **Regression test:** `crates/agora-node/tests/hook_mail_late.rs`
  `a_verdict_answered_after_the_hooks_budget_is_neither_kept_nor_given`. Seen failing first (the late answer carried
  `mail: block`), then passing three runs in a row; the proof now prints `PROBLEM NOT REPRODUCED`.
- **Residual:** a node held up between the trial of the rule and its commit (after the first check) may report a stop `working`
  that is let through. The screen corrects it after `trust_ms`.

## Checked and sound

- **No sender text in any output:** the node's answer carries a word and a count only, the hook rebuilds the fixed line from the count
  (at most 9999), and the event name comes from its own command line, checked as a word.
- **A refused report gets no mail:** `check_inside` (the process tree) runs first, and the answer is kept and given only after
  `report_hook` accepted the report.
- **Runs:** a previous process's token is refused, and the per-run state resets with each run.
- **Bounds:** the 3-in-a-row count resets only on a stop let through. The hook and the typed wake share one `wakes` list and one
  budget, and a block sets `told`.
- **Amendment C:** it holds on the stop only. "A person started it" matches `tick`'s rule.
- **Locks and panics:** no two of the supervisor, broker and notices locks are held at once, and nothing in scope can panic.
- **Codex vs Claude Code:** a context line goes only to `UserPromptSubmit` and `PostToolUse` in both manifests, and Codex's Stop never
  gets `hookSpecificOutput`.
- **Consent:** `wake_terminal()` reads `off` while `mesh.standby` is off, and a kind without `[mcp]` gets no mail facts.

## Validation

See the commit messages of the two fixes. In short:
- `cargo fmt --all --check`;
- clippy for agora-mesh and agora (`--all-targets`, `-D warnings`);
- the agora-mesh tests and `agora --bin agora`;
- agora-node `--test mesh_notice` and `--test self_report`, and agora `--test self_report`;
- the two proofs after the fix, and each regression test three times.
