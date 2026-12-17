# A node-launched `claude --resume` continues under a new session id, and the node keeps the old one

gmktec-ubuntu/agent-42, 2026-12-17, from the doctor audit (agent-224's card). This is a capture: it is read-only and was taken from
files already on gmktec-ubuntu. No real agent was started for it. It led to [ADR-0118 Amendment D](../adr/0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md#amendment-d-proposed-follow-the-id-claude-code-continues-under-after-a-node-launched-resume),
which is Proposed.

## What the doctor said

`agora doctor` on gmktec-ubuntu (0.3.82) printed `agent-32 · A report named a different conversation` and the same line for
`agent-42`. In the node's ledger (`<data>/sessions/ledger.json`), both entries have `session_mismatch: true`.

## What happened (Claude Code 2.1.348, Linux)

The machine restarted on 2026-12-16. At 12:17 local time (UTC+2) the node brought its agents back
(`auto_resumed_at_ms`). Each agent's systemd scope shows how it was started: `claude --resume <held id> --mcp-config … --settings
<data>/hooks/<agent>.json`. That command has no `--fork-session`.

| | agent-42 (folder `Agora`) | agent-32 (folder `cobaltdb`) |
|---|---|---|
| Id the node held and resumed | `6a5c3295…` | `5443c74f…` |
| New transcript file created (`~/.claude/projects/<folder>/`) | `5acc2cb0….jsonl` at 12:32:07 | `45b6954e….jsonl` at 12:32:20 |
| Old file's last write | 12:32:07, nothing since | 12:32:20 |
| Node's notice `agent.session_mismatch` | flag set (no chat line kept) | 12:32:20 |
| Verified switch in `session-switches.log` | none | 12:33:44, `source: resume`, previous `5443c74f…` |
| Id the ledger holds now | `6a5c3295…` (old) | `c78ca159…`: an older conversation picked with `/resume`, still growing |

- **The new file continues the old conversation.** `5acc2cb0` starts with `session-owner`, then a copy of the old file's last
  compacted segment: a `compact_boundary` on line 3, with timestamps from 2026-12-12 and `version` 2.1.341. Then new turns, with
  `version` 2.1.348, from 10:32Z. The person works in the new file; the old one stopped.
- **Compaction is not the cause.** The old file holds 21 automatic `compact_boundary` entries under one `sessionId`, and the new
  one holds 6. An automatic compaction keeps the id.
- **The new file is created at the first turn, not at the launch.** Both new files were created 15 minutes after the launch, when
  each agent took its first turn.

## Why the node kept the old id (read from the code; the node does not log the reason)

- The launch's `SessionStart` (`source: resume`) arrived at about 12:17. At that time the new id's transcript did not exist yet.
- `accept_session_start` (`crates/agora-node/src/daemon/mod.rs`) adopts a resumed id only if `session_list::list` finds it in the
  run's account and project ("A resumed transcript must already exist"). So it refused.
- Every later report names the new id. `report_hook` refuses it as `session`, and the node records one mismatch for the run. No
  further `SessionStart` comes.
- agent-32 left this state only because someone ran `/resume` to an existing conversation at 12:33. That switch passed Amendment B.

## What it means for the person

- **A node restart resumes such an agent at the old conversation.** A restart or update (`agora down`, the root updater, a reboot)
  would run `claude --resume 6a5c3295…` for agent-42. That is the conversation as of 2026-12-16 12:17, without today's work.
- **The same happens again after each resume.** Every agent the node resumes on this Claude Code version is affected.
- **How to tell, per agent, in one minute:**
  1. Read the held id: `jq -r '.entries[] | select(.agent_id=="agent-42") | .session_id' ~/.agora/data/sessions/ledger.json`.
  2. List the folder's newest transcripts: `ls -t ~/.claude/projects/<the folder with / as ->/*.jsonl | head -3`. The folder is
     the entry's `folder`, for example `-home-ersinkoc-Codebox-Agora`.
  3. If the newest file being written is not the held id, the next restart resumes the old conversation. `agora doctor`'s
     `A report named a different conversation` line points at such an agent, but see the stale case below.
- **What to do until Amendment D is decided.** In that agent's terminal, run `/resume` and pick the newest conversation. Claude
  Code then sends a `resume` `SessionStart` whose transcript exists, Amendment B adopts it, and `session-switches.log` records it.

## A doctor line that stays after it is resolved

agent-32's ledger holds the conversation it really continues, and still has `session_mismatch: true`. The flag is cleared only by
a new run (`ledger.rs`, `AgentStarted`), never when the held id changes. So the doctor keeps saying "The saved conversation is
unchanged" after a verified switch changed it. The fix clears the flag when an `AgentSessionReported` changes the held id, with a
red test. It waits for `ledger.rs` to be free (t-9888 holds it) and touches no adoption rule.

## Not checked

- Whether Claude Code forks on every `--resume`, or only when the version changed in between (2.1.341 to 2.1.348 here) or when the
  resumed transcript ends in a compacted segment. Both agents here had both.
- macOS and Windows.
- A new capture needs a scratch agent, which is a real-agent run and needs the person's OK. The leader did not ask for one.
