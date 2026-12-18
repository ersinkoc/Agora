# ADR-0118 Amendment D, option 1: the node chooses the id it resumes under (build plan, for review)

gmktec-ubuntu/agent-42, 2026-12-17. [ADR-0118 Amendment D](../adr/0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md)
was accepted with option 1 (the maintainer, relayed by agent-224). This note is the build plan, for agent-224 and agent-246, before
any code. The problem is in the [first capture](2026-12-17-claude-resume-forks-the-session-id.md): a node-launched
`claude --resume <held>` continues under an id the node does not hold.

## The capture (2026-12-17, the maintainer's OK for one short run)

- **Setup.** Claude Code 2.1.351 on gmktec, print mode, model haiku, one one-word turn per call, run in a scratch folder. The two
  transcripts and the folder were removed afterwards.
- **First call.** `claude -p … --session-id A` reported session A and wrote `A.jsonl`.
- **Second call.** `claude -p … --resume A --fork-session --session-id B`:
  - it reported session B, not A;
  - it wrote `B.jsonl`, which carries A's entries (the same entry uuids, each with `sessionId` B) and then the new turn;
  - `A.jsonl` stayed byte for byte the same.
- **So the flags work together on 2.1.351.** The conversation goes on under the id the node chose, and the old transcript is untouched.
- **When the new transcript appears.** In print mode the turn comes at once. The first capture showed that interactively the new id's
  transcript appears only at the first turn. A resumed agent that never takes a turn therefore leaves no transcript under its new id.
  Design point 3 covers that case.

## Design

1. **Manifest: an optional `[resume] fork_args`** (engine 41), for example
   `fork_args = ["--fork-session", "--session-id", "{new_session_id}"]` in the claude-code manifest.
   - **Where it goes.** It is appended to `argv` and to `continue_argv`, never to `fresh_argv` (ADR-0179's "start the id that never
     existed").
   - **Checks.** The arguments must be spawnable and carry `{new_session_id}` exactly once. They carry no `{session_id}`, no
     `{continue}` and no NUL.
   - **Agents stay data.** Only the claude-code manifest uses it, and another kind gains it by a manifest line.
   - **Older nodes are safe.** An older node never reads it: an engine-41 manifest is refused there and the built-in one is kept.
2. **The node chooses the new id before the launch.** `Supervisor::argv_for_resume` gets a held id that is safe on a command line
   (`argv_safe`) and a kind with `fork_args`. It then:
   - makes a new UUID, `new_session_id()` as for a first launch;
   - adds `fork_args` with it;
   - returns it as the run's session from then on (the third value it already returns for `[session] id_args`).

   All three callers store it as the agent's session and write the ledger before the program starts, as a first launch does:
   - the node's resume at start (`supervisor/resume.rs`);
   - the restart after an agent ended (`supervisor/lifecycle.rs`);
   - continuing an earlier conversation that the start picked (`supervisor/start.rs`, ADR-0154). That one builds its command with
     its own helper in `supervisor/config.rs` from `[resume] argv`, not through `argv_for_resume`, and gets the same fork there.

   Today the lifecycle path keeps the new id only when the resume is not native (`if !native`). That rule becomes "whenever there
   is one".
3. **A held id with no transcript yet falls back to the one it forked from.** The ledger entry gets `fork_of`, the id the run was
   resumed from. It is set with the new id and is absent in an older entry. At the next resume of that agent:
   - **The new id's transcript exists:** checked with the kind's `[sessions]` lookup, in the run's account and project, the way
     Amendment B's switch check does (`session_list::list`, or `[sessions] id_filename` where the kind has it). The node then resumes
     the held id, with a newer fork, and clears `fork_of`.
   - **It does not exist** (the agent never took a turn): the node resumes `fork_of` instead, with a new fork id, and keeps `fork_of`
     as it was. Without this, `--resume <new>` would fail ("no conversation found"), and ADR-0179's fresh start would begin an empty
     conversation under that id, losing the one the person had.
   - **A run that has `fork_of` is never started fresh** (`fresh_argv`): that rule stays for a first-launch id that crashed before
     any input.
4. **Hooks need nothing new.** The resumed run's `SessionStart` (`source: resume`) names the new id, which is already the held id,
   so it is accepted as a report of the run's own session (Amendment B's `session == previous` path). No adoption and no candidate.
   A report naming `fork_of` or any other id goes through Amendment B and C as today. The doctor's `session_mismatch` is cleared
   when the held id changes; that fix is already in.
5. **Not changed:**
   - a first launch's `[session] id_args`;
   - ADR-0179's `fresh_argv`;
   - the Chat view's transcript reading (it follows the held id);
   - child, subagent and one-shot sessions, which never move the held id;
   - Codex and other kinds, which have no `fork_args`.

## Steps (each under an hour, each diff to agent-224 and agent-246 before its push)

1. **agora-adapters.** The `fork_args` key, its checks, engine 41, and manifest tests:
   - accepted;
   - refused without `{new_session_id}`, with it twice, with `{continue}` or `{session_id}`, with a NUL;
   - an engine-40 reader refuses an engine-41 manifest.
2. **agora-node.** `fork_of` in the ledger (read, write, absent in old entries), and `argv_for_resume` with the fork and the fallback
   of design point 3. Unit tests cover:
   - a resume with `fork_args` gets a new id, written before the launch;
   - with no transcript under the held id, the resume uses `fork_of`;
   - with one, it uses the held id and clears `fork_of`;
   - `fresh_argv` is never taken with `fork_of`;
   - a kind without `fork_args` is unchanged.
3. **The three callers and an integration test with `agora-fake-agent`.** The fake agent learns `--fork-session --session-id <new>`:
   it copies the resumed transcript under the new id at its first turn and not before, as Claude Code does. The test covers:
   - a node restart resumes the agent;
   - the held id changes to the node's new one;
   - a second restart before any turn resumes `fork_of`;
   - a restart after a turn resumes the new id;
   - the hook report of the new id is accepted.
4. **The claude-code manifest's `fork_args`.** The manifest's `version` changes; the ADR's "Built" note, ADR-0060's resume section, a
   changelog fragment, and the follow-ups line removed.

## Questions for the reviewers

- **Older Claude Code versions** were not captured (only 2.1.351). A version that does not know `--fork-session` with `--session-id`
  would refuse to start, and the node would see a failed resume. The manifest has no per-flag program-version gate. Options:
  - accept it, since the shipped manifest follows the reviewed Claude Code version;
  - or add one in step 1 (as `[hooks] windows_powershell_min_version` did for hooks, engine 40).
  The proposal is to accept it and say so in the note.
- **Is `fork_of` enough with one level?** A chain A → B (no turn) → B' (no turn) keeps `fork_of = A` throughout, because the
  fallback never replaces `fork_of` with an id that has no transcript. That is the intent.

## Changes while building step 2

- **The new id is recorded after the launch, not before.** No resume path writes the session ledger before its program starts, a first
  launch included. The node holds the pair `(new id, the id it was resumed from)` on the agent from its start; the node's tick writes it
  to the session ledger as `fork_session` and `fork_of` (as it writes `picked`), and `AgentSessionReported` records the new id. The pair
  holds only while `fork_session` is still the held id, so a session switch since (ADR-0118 Amendment B) needs no clearing. No new event,
  no schema change, ledger `VERSION` stays 1.
- **Design point 3, "clears `fork_of`".** When the held id's conversation exists, the resume forks from it and `fork_of` becomes the held
  id. It is not cleared. So a chain A → B → C reads back one step at a time.
- **Where the absence is proved.** A cold resume (`agent.resume`, mail) already looks outside the supervisor's lock (ADR-0179). It now
  falls back to `fork_of` when the held id is proved missing and `fork_of` is not, and refuses (`agent.session_missing`) only when both
  are missing. A crash restart runs under the lock, so the restarts of one tick share a 50 ms bound for their looks. Past that
  nothing is proved and the held id is resumed. The bound counts from the start of the tick, where the restarts are planned (a deferred
  restart's spawn comes later, but its look is part of its planning), so the fallback in a crash restart is best effort; the cold resume,
  which looks outside the lock, covers the rest. The check runs only for an agent whose session the node forked. A pair that names
  the same id twice is never kept (agent-249's read).
- **`continue_argv`.** The fork arguments go just before the message argument, so the message stays the last argument as the manifest
  put it.
- **When the manifest line ships (the leader, 2026-12-17).** The engine-41 code ships in 0.3.83: the parser, and the node's fork with
  an empty `fork_args` behaving as before. The `fork_args` line in `manifests/agents/claude-code.toml`, with its `min_engine = 41`, is a
  separate commit after 0.3.83 is installed on every machine, in 0.3.84. Registry manifests reach nodes before the nodes update, and
  an engine-40 node would otherwise drop the claude-code manifest.
- **The spawn → tick window (the leader's take-up case, 2026-12-17).** A node that ends between a forked resume's spawn and its next
  tick, about 100 ms, leaves the run unrecorded. The next node takes it up with the old id held, refuses the run's reports naming
  the new id (`session_mismatch`), and its next resume forks the old id again. The unrecorded transcript stays on disk; the person
  can pick it (ADR-0154). Accepted for now and covered at supervisor level (not a real take-up from the holder) by
  `a_run_under_an_id_the_node_never_recorded_is_refused_and_the_next_resume_forks_the_held_one`; recovering it is t-10311 (built
  2026-12-18: the forked id is written to the ledger before the spawn; see ADR-0118 Amendment D's build note).
