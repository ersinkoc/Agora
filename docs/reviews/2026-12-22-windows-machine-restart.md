# A Windows machine that restarts: what is lost, what comes back

2026-12-22, white/agent-169, t-13371 (findings F518465 to F518489), on c1177375d. The question: what does a log off, a shutdown or a
restart of a Windows machine do to the agents an Agora node runs there, and what does the person get back after the next login?

**How it was tested.** Own homes and the fake agent only (`front_door.rs`, Windows): a node, its supervisor, the keeper (holder) and
three agents (one structured, two in terminals). A session's end was given as Windows gives it to the node: the `WM_ENDSESSION`
message posted to the hidden window of the test's own node, found by its process id (never by its class alone: the live node on the
machine has the same one). Agents were ended by force or ended themselves, before or after that message. No machine was logged off,
shut down or restarted: what Windows itself does at a real one was not seen.

## Findings

| | What happened | Now |
|---|---|---|
| F518465 | Windows tells a session's processes of its end in the order of their shutdown level, highest first, console control events included. Agora set none, so the node and the agents it runs (all at the default 0x280) had no order. | The node asks for 0x3FF (told first, `hear_session_end_first`); its supervisor for 0x100 (ended last, `end_with_session_last`). A child starts at the default again (test). |
| F518466 | The supervisor hears no session end (no window of its own) and holds the node in a job that ends with it: ended before the node, it would end the node before the node had heard. | Ended last (above). It ends because the node's exit code is 0; it started no second node in any run (asserted). |
| F518467 | An agent that exits 0 by itself before the node hears of the session's end is recorded as finished (`end "self"`): not offered to Resume, not brought back by `resume = "auto"`. Red twice. | Mended in t-15523 (ADR-0060's note of 2026-12-26): at a certain session end such an end in the 10 s before is taken back, offered and never brought back by itself; the test runs. With F518465 the node should hear first; not seen at a real log off, and what Claude Code and Codex exit with when Windows closes their console was not measured. |

## Read, and shown, with nothing to fix

- **An agent killed** (any end that is not 0) before the node hears is taken for a crash and started again a second later, so it is
  running when the session ends and is interrupted after it (20 ms and 3 s ahead: green).
- **The node hears first**: no agent is recorded as ended; after the next start all are interrupted and offered (green).
- **An agent slower to end than the node** is never seen ending: interrupted (green).
- **A power cut**: nothing is written at the end, and the ledger already holds every running agent (it is written when an agent
  starts, reports its session and ends), so every agent is interrupted at the next start and offered (green). Its last state
  (working or idle) is written only with the next write: after a cut it can be older, which decides whether a working agent gets the
  one message to carry on.
- **After the login**: nothing of Agora runs before it (a logon trigger). With `resume = "auto"` the agents that have a session come
  back by themselves, 8 at once, then the rest 5 s apart, 16 at most; plain terminals stay offered. The desktop app opens only when
  the person opens it.

Tests (`crates/agora/tests/front_door.rs`, Windows): `a_windows_session_end_heard_first_leaves_every_agent_to_resume`,
`a_windows_session_end_that_reaches_agents_first_leaves_them_to_resume`, `a_windows_session_end_heard_3_s_after_the_agents_ended`,
`after_a_power_cut_every_agent_is_offered_to_resume`, `a_windows_session_end_heard_after_an_agent_ended_cleanly` (green since t-15523,
with `a_clean_end_long_before_the_session_end_stays_finished`, `an_agent_stopped_just_before_the_session_end_is_not_offered` and
`a_session_end_called_off_takes_no_clean_end_back`);
`a_process_that_hears_the_session_end_first_does_not_pass_it_to_its_children` (`agora-platform`).
