# 0211. Unread mail follows a conversation resumed after a full restart
Status: Accepted (2026-12-24, the maintainer, in agent-305's window)
Date: 2026-12-24

Proposed by agent-169 for card t-15250 (agent-305 asked for it; the decision t-13642 left open in follow-ups, "Unread messages after a
full restart"). The maintainer accepted it with the answers to its open questions as proposed: a member who may resume the agent gets the
mail too, a kept file waits 24 hours, and the node's fork of a conversation counts as the same conversation. No schema change.

## Context

An agent's ordinary mesh inbox lives in the broker's memory, keyed by agent id, and the node keeps a durable copy of it per run:
`<data>/inboxes/<run id>` with its read mark `<run id>.read` (ADR-0079, ADR-0147; `crates/agora-node/src/inbox_store.rs`). When the
keeper holds the agent's process through `agora down` and `agora`, the next node takes the same run up and the file comes back with
its unread items and read mark (`server.rs` `bind_handoff_run`).

After a full restart (`agora down --agents`, a reboot, the keeper ending) the process is gone. The agent comes back only as a new
run: the node's automatic resume, a person's "Continue one", or a resume for mail all start a new process with a new run id
(`supervisor/helpers.rs` `process_run_id`) under the same agent id and, normally, the same native conversation (`session_id` in the
session ledger, or the node's fork of it, `fork_session`/`fork_of`, ADR-0118 Amendment D). At the node's start the file of a run nobody
takes up is removed before the first automatic resume runs (`daemon/node.rs`: `plan_lost_mail`, `sweep_inboxes`, then `resume_round`),
and since t-13886 each sending agent is told once that its items were deleted (`notice=gone route=none reason=deleted_at_restart`).
So a conversation that goes on after the restart has lost what it was sent (seen in the 2026-12-23 Linux rehearsal; the install guide
warns about it since t-13642).

What each kind of stop leaves in the session ledger (`crates/agora-node/src/ledger.rs`):
- `agora down --agents` stops the node first and then ends the keeper with its agents (`crates/agora/src/frontdoor.rs`, `down`,
  `stop_holder`). No node watches the agents end, so their entries stay unended; the next node finds their processes gone and marks
  them interrupted (`interrupted_at_ms`, `Entry::interrupted`), with no end and no `stop_asked`. While the node stops, its run hook
  leaves each inbox file in place (`daemon/node.rs`, `set_run_hook`: no unbind during a stop or shutdown), so the files are there at the
  next start, and its sweep removes them (`spare_runs` in `mesh_server/server.rs` spares only an interrupted agent whose process is not
  surely gone).
- A machine shutdown or reboot leaves the same: the node's shutdown keeps the files, and the agents' entries are found interrupted.
- A run that ends by itself while the node runs goes dormant (ADR-0167 Amendment B, t-6322): its inbox file is kept, with its read mark,
  for 7 days (`go_dormant`, `DORMANT_KEEP_MS`) and its mail resumes it. This record does not change that case.
- A stop from the window, an agent stopping its helper, a grant's end or the node's own policy writes `stop_asked` first and records
  `end = "request"` (`Ledger::ask_stop`, `Ledger::end_in_wait`); the run's end removes its inbox file (`InboxStore::unbind`), and such an
  entry is never brought back by itself.

There is a precedent for carrying across runs: a dormant agent resumed for mail runs as a new run and keeps the records of the run that
ended (`CarriedRuns`, t-6322, ADR-0167 Amendment B), keyed by agent id and project, until the agent leaves for good.

What decides who may read the mail today is the run binding: the mesh server gives an inbox only to the agent's own mesh session, the
inbox is the agent's (not a person's), and the agent's project scopes who may write to it (ADR-0147 point 7). The session ledger records
no person who started an agent (only `parent_agent_id` for an agent started by an agent, and `start_grant_id`).

## Decision

1. **A conversation that may be resumed keeps its unread mail through the restart.** At a node's start, the inbox file (and read mark)
   of a run nobody takes up is not removed when its ledger entry is one the node could resume in the same conversation: the entry is
   interrupted (not ended, no `stop_asked`, not forgotten); it has a native conversation (`session_id`, or a fork pair); and its kind can
   resume. So the two main cases, `agora down --agents` and a machine shutdown, keep it. A dormant run's file stays kept as ADR-0167
   Amendment B keeps it; a stop someone asked for has already removed its file. The file is kept for the agent id (as `CarriedRuns` keeps a run),
   with the time it was first kept; a second start before any resume keeps it as it is and does not restart that time. Every other file
   goes as today, with t-13886's notice.

2. **The mail goes to the next run only if that run continues the same conversation.** All of these hold, checked by the node when the
   new run starts (`control/execute.rs`, `resume_agent_who`, the one path for the automatic, the person's and the mail resume):
   - the same agent id on the same machine (the file never leaves the node, and is never sent to the hub);
   - the resume continues a conversation (not `new_session`): the recorded `session_id`, or the node's own fork of it (`fork_of` names it);
   - the resume's folder and project checks passed (ADR-0052; and ADR-0209's, if it is accepted): a resume refused with
     `agent.folder_changed` gives nothing.
   The new run then gets the kept items and the kept read mark, as a run taken up from the keeper does; what came in for the agent
   after the restart is numbered above them.
   The hand-over is durable before anything goes: the kept file is removed only after the new run's own file holds the items. A crash in
   between gives them to the agent once more at worst, never not at all.

3. **A new conversation does not get it.** A person may continue a conversation they stopped (`resume_agent_who` takes an entry ended
   on request): that run gets no earlier mail, since the stop removed it, as today. "Start again", a resume that falls back to a fresh session (a kind with no conversation to
   continue, ADR-0060), a new agent in the same folder, or an agent on another machine get none of it. The kept file goes then, and each
   sending agent gets t-13886's notice at that moment (`notice=gone route=none reason=deleted_at_restart`, the same words: the items are
   deleted, send them again if they still matter), planned in `<data>/inbox-lost.json` before the file goes, as now.

4. **"The same person" is not a condition.** The mail is addressed to the agent in its project, not to the person who started it, and
   the ledger records no such person. Who may bring the agent back is already decided where it is checked (T15a): a person's resume needs
   a trusted device's signature over that agent id, and the automatic one needs the machine owner's own policy. A member who may resume
   the agent continues its conversation and so already sees everything that conversation was told; its unread mail is no more than that.
   Adding a "started by" field to decide this would change the ledger and the resume for no protection the signature does not give.

5. **Bounded.**
   - A kept file waits at most 24 hours (as the lost-mail notices do), and only while the ledger entry stays resumable; a person's stop,
     a forget, or the time passing removes it, with the notice of point 3.
   - While it waits, a sender is told nothing at the start. If an item stays unread ten minutes while kept, its sender gets the notice a
     dormant agent's mail gives (t-6459), with a reason word of its own for a kept interrupted run, once. A sender is told at most twice about
     the same items, "unread" and later "deleted", and never the same notice twice.
   - The file keeps its present limits (twice the ring and 8 MiB), and a kept file counts towards no other agent.
   - An `ask` whose sender stopped waiting is given back as the item it is; its answer reaches the sender as an ordinary reply, as for a
     run taken up from the keeper.

6. **Nothing else changes.** Mail stays untrusted data (T4): the node's own fixed notice (ADR-0147) is what tells the agent, never an
   item's text. A message a person wrote from a window (provenance `person:<id>`) follows the same rule. The hub cannot make the node give
   a kept file to another agent: the node decides by its own ledger.

## Consequences

- An agent that resumes its conversation after a reboot or `agora down --agents` reads what it was sent before, instead of its senders
  learning, minutes later, that the mail was deleted. The install guide's warning (t-13642) can say so once this is built.
- A sender is told "deleted" later than today (when the agent starts a new conversation or after a day), and is told nothing in the case
  that matters most, the agent coming back.
- The node keeps a little more on disk for up to a day for each interrupted agent.
- ADR-0210 (a person pauses all agents before a restart; Accepted, not built yet) keeps a paused agent's mail for 7 days, as for a dormant
  one. If it is accepted, a pause's own keeping wins over the 24 hours here: a paused agent's mail is never removed by this record's limit
  while it stays paused, and the same check of point 2 decides who reads it.

## Verification (when built)

With `agora-fake-agent` and a node restarted without its keeper:
- Two unread messages, `agora down --agents`, `agora`: the automatic resume of the same conversation reads both, with the earlier read
  mark (an item it had read is not counted again); a message sent after the restart is numbered above them.
- The same through a person's "Continue one", and through a resume for mail.
- "Start again" and a fallback to a fresh session get nothing, and each sending agent gets one `deleted_at_restart` notice then.
- A resume refused with `agent.folder_changed`: nothing given, the notice when the file goes.
- A person's stop, a forget, and 24 hours: the file goes with one notice each; a node start in between tells nobody twice and nobody zero
  times. Two starts in a row before any resume keep the file, and the 24 hours count from the first.
- A sender whose item stayed unread ten minutes while kept, and was then deleted: exactly one "unread" and one "deleted" notice.
- A crash between the new run's file and the removal of the kept one: the items come once more, none is lost.
- A forked conversation (`fork_of`) gets the mail; another agent's resume never does.
