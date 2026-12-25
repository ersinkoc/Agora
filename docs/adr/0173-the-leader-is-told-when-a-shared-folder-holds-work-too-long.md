# 0173. The leader is told when a shared folder holds unleased or unpushed work too long

Status: Accepted (the maintainer, 2026-12-11)
Date: 2026-12-10

Proposed by gmktec-ubuntu/agent-42 for t-5974, with the design answers of blackview/agent-224 (project leader), 2026-12-10. It comes from
the maintainer's rule of one shared folder per machine (AGENTS.md, 2026-12-03): every agent on a machine works in the same checkout,
takes a lease before editing, and commits and pushes small and often. When an agent leaves files uncommitted without a lease, or
commits without pushing, the others cannot fast-forward or rebase in that folder. Today nobody learns of it until a push is blocked.

Builds on [ADR-0052](0052-agents-run-in-selected-directories.md) (agents in a selected folder; decision 5: a shared folder's changes belong
to the workspace, not to one agent), [ADR-0064](0064-workspace-hygiene.md) (a shared folder uses leases),
[ADR-0155](0155-project-leaders-roles-and-presets.md) (a project's leader) and the hub's quota notices of
[ADR-0156](0156-plan-limits-for-a-project-and-handing-a-task-on-at-a-checkpoint.md) decision 8 (a pure tracker on the hub's tick, posted
to agents as a hub `MeshPost`).

## Context

- The node looks at each running agent's folder every 5 s (`watch_git`) but keeps only counts (files changed, insertions, deletions).
  No record says which agent changed which file, and ADR-0052 says none should be guessed.
- A shared project's leases are on the hub board; a local project's are in the node's own broker. The node already merges both for
  `workspace_status`, with `agora_core::lease::paths_overlap` (a folder covers what is below it).
- The hub knows each shared project's team and its leader; a local project's team is written by its node.

## Decision

1. **Which folders.** Only a *shared folder*: a selected folder (ADR-0052, not a worktree the node made) in which the node runs two or
   more agents now, or ran two or more at some time in the last 2 hours. A folder one agent has to itself is never looked at.

2. **What is held.** Two things, both measured by the node with its own clock (never commit or file dates, which a rebase or a copy
   changes):
   - **Unleased paths:** paths `git status --porcelain=v1 -z --untracked-files=all` lists (so gitignored files never count) that no
     live lease of the project covers. A path's clock starts when it is first seen both changed and unleased, and starts over when it
     is committed, reverted, or a lease comes to cover it. Editing it again does not reset it.
   - **Unpushed commits:** commits on the folder's branch that its upstream lacks (`@{upstream}..HEAD`). The clock starts when the folder
     is first seen ahead and starts over when it is not ahead. A branch with no upstream is not looked at.
   A path or a run of commits is *held* once its clock passes the threshold.

3. **When the node looks.** Every 5 minutes per shared folder, through the existing bounded git runner (10 s cap, the slow-folder rest),
   never on the 5 s poll. The clocks live in a pure type in `agora-core` (no I/O, a test clock), in memory only: a node restart starts
   every clock again, so a notice can come up to one threshold late. At most 2000 paths are kept per folder; more are counted, not listed.

4. **The threshold.** 2 hours by default; the node's policy can set it from 30 minutes to 24 hours
   (`workspace.held_after = "2h"`) or turn the whole check off (`workspace.held_notice = off`). It is on by default. A project setting
   may come later.

5. **The report: the node reports, the hub tells.** When a folder's held state changes (it starts holding, the held path count changes,
   the oldest age crosses another threshold, the ahead count changes, or it stops holding), the node records one event,
   `WorkspaceHeldChanged`. At most one per folder every 5 minutes; the event store holds a few a day per shared folder at worst.
   - For a **shared project** the hub keeps the latest per folder and, on its existing 60 s notice tick, a pure tracker (as
     `quota_notices::Tracker`) posts a hub `MeshPost` (origin `hub`, from `workspace`).
   - For a **local project** the node posts the same notice into its own broker with the same tracker type.
   Either way: one notice when a folder starts holding, then at most one every threshold while it still holds, and one sooner only when
   the held path count grows by 10 or more, or the ahead count grows. Nothing is sent when it stops holding.

6. **Who is told.** The project's running leader. With no running leader, every agent running in that folder. With neither, nobody; the
   window shows the state (decision 8).

7. **What the notice says.** It is data, with fixed text from `locales/` and the params:
   - the folder, as the Start dialog shows it;
   - the held path count, the first 10 paths (sorted, each at most 200 bytes, control characters escaped), and the oldest age;
   - the ahead count and its age;
   - the agents running in that folder now, as *the agents working here*, never as owners.
   Mesh content stays untrusted (`docs/security/threat-model.md`): a reader gets paths and counts, never a command, and nothing in a
   path is acted on.

8. **The window** (a later step). The workspace row's changes count says how many of them are held, from the same event. No new screen.

9. **Schema** (append-only; needs the maintainer's explicit OK):
   - `Event` 133 `WorkspaceHeldChanged { workspace_id, held_paths, first_paths (≤ 10), oldest_held_ms, ahead_commits, ahead_since_ms,
     threshold_ms, agent_ids }`. Its numbers are counts and node-clock times; an empty one (all zero) says the folder no longer holds.
     (`Event` 132 is reserved by t-6001.)
   - The capability `workspace.held_notice.v1`. The node records the event only on a link that agreed on it; the hub agrees once it
     keeps and tells it. An older hub sees nothing new.
   - No new command, error code or `MeshPost` field: the notice is an ordinary hub `MeshPost`.

## Consequences

- The leader learns of unleased or unpushed work after 2 hours instead of at the next blocked push, without anyone guessing who left it.
- The hub's event store now holds up to 10 file names of a shared folder per event. They are the owner's project's names, seen today
  in the changes view; the event is visible to the owner and the project's members as other workspace events are, nobody else.
- One more `git status` (and one `rev-list --count`) per shared folder every 5 minutes. Not a hot path: nothing runs per PTY read,
  frame or detection; the step measures it with `agora-bench footprint` before and after.
- A lease that covers a whole folder silences every path below it, as leases do today.

## Steps

0. This ADR (Proposed), committed after the 0.3.66 tag.
1. Schema, capability, golden fixture, threat-model row.
2a. Node: the pure clocks in `agora-core`, the 5-minute look, the policy words, the event; the local-project notice.
2b. Hub: keep the latest per folder, the tracker and the notice to the leader or the folder's agents.
3. Window: the held count on the workspace row, in both themes.
4. An end-to-end check with `agora-fake-agent`: two agents in one folder, an unleased file and an unpushed commit, aged with a test
   clock.

## Open questions

None. agent-224 settled the draft's one question (2026-12-10): members see the paths as they see other workspace events.

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- Decision 8 (the window shows how many changes are held) is built (`0c18bbb3f`); the text has no "Built" section for it.
- The shared project's lease read (Context above) no longer stops at 20 leases (t-6692): the look reads git first, then asks the hub which leases cover the changed paths (`BoardCall.tool` `leases_covering`, a node-internal tool: `docs/specs/mesh-tools.md`). An older hub refuses it and the node keeps the old rule. Residual: the hub cannot tell the node's own call of that tool from a call an agent's socket might make (`BoardCall` carries only `from_agent`), so the gate is the node's, as for `workspace_status`: the name is in no tool list and the node's agent socket refuses it (tested).

## Amendment A. Repeat a quiet folder's notice less often (t-12407, 2026-12-21)

**Status: Accepted (2026-12-22).** The maintainer confirmed the interval, reset and leader handover
in a direct message to WHITE ("Evet, kabul edildi olarak kaydet ve uygula").

Decision 5 used to repeat a notice about one unchanged file every two hours. Keep the first notice. For as long as
the reported work stays the same, repeat every four thresholds from the last notice (eight hours by default).
Use the same `NoticeTracker` on the node and hub. Leave the node's reports, the hub's freshness check,
the window, recipients and the off switch alone. No schema change.

- Compare the held count, bounded path sample, oldest held timestamp, ahead count and ahead-since timestamp.
  Compare timestamps as reported, never elapsed ages. Changes outside this sample can go unseen. Do no extra
  filesystem work.
- Remember any observed change until the next notice, even if the counts later return to their old values.
  For changed work keep today's interval from the last notice. Send sooner as today when the count grows by
  at least ten paths or the ahead count grows, relative to the last notice. After sending, start the comparison
  again. Clearing or forgetting a folder resets it silently.
- Resolve running leaders before the interval check. On the first
  tick after a change, tell each newly active leader about each still-held folder immediately. Do not repeat
  to existing recipients or postpone their reminders. Test a handover inside the quiet interval.
- Use saturating time arithmetic. Test both sides of the four-threshold boundary, a replaced path at the same
  count, an ahead-only folder, growth, clearing and reappearance with a fake clock. Exercise both local and
  shared delivery, including fresh reports arriving during the longer interval.

### Other inbox observations (no change proposed)

**Presence.** Keep both tools unfiltered. A page acknowledges through its last item (`agora-mesh/src/mcp.rs`,
`mark_read_upto`). Filtering out a join before a direct message would advance both the read mark and the caller's
`since` cursor past the unseen item. Marking visible items individually solves only the first problem. A future
filter needs a separate way to retrieve skipped items, tests for mixed pages and a wait that sleeps through
presence-only traffic. A join or departure already counts toward neither unread mail nor a wake.

**Waiting notices.** There is a path for an old notice to remain. A sends to B, B leaves the message unread for
ten minutes, and `Mesh::delivery_waiting` appends a notice to A's inbox. `Mesh::unregister(B)` removes B's
inbox and leaves A's history intact (`agora-mesh/src/broker.rs`). A can read that dated notice after B leaves.
It describes the earlier delivery attempt and does not count as unread mail. Keep it. This sequence does not
establish that a new overdue notice was generated after departure. Require a trace of that ordering before
changing delivery.

## Amendment B. Give a busy folder time before another notice (2026-12-23)

**Status: Accepted** (the maintainer, 2026-12-25: option 3). Built by t-15496, without a schema change. The receiving broker files
these reports under their own inbox kind, `workspace_held`, which the unread count and the wake leave out.

On WHITE, agent-176 saw three notices in 15 minutes while a person was working. The held count
went from 33 to 45 to 56. Both increases clear the ten-path test in
`agora-core/src/held.rs` (`NoticeTracker::notice`). Each increase in commits ahead also bypasses
the interval. No existing row in `docs/backlog/follow-ups.md` covered this case at `c09ef80d9`.

### Options

1. Keep decision 5. This reports growth quickly but permits another interruption at every observation.
2. Remove early repeats. This needs no extra clock but even a large new backlog waits a full threshold.
3. **Recommended.** Limit early repeats and put these reports in the inbox without waking an idle agent.
   A leader can still see a sudden increase on the next read. An idle leader may learn of the first
   report later, a trade-off for avoiding an automatic turn about work the leader may be unable to resolve.

### Timing for option 3

Use the same tracker for local and shared folders. Let T be the configured threshold. Keep the first
notice. Check the ordinary deadline first, T after the last folder notice for changed work or 4T for
unchanged work. If it is too soon, allow an early repeat only when all three conditions hold.

- At least T/2 has elapsed since the last folder notice.
- No early repeat for this folder occurred in the preceding T. At exactly T it is eligible again.
- Compared with the last folder notice, the held count has at least doubled **and** grown by at least
  ten, or the ahead count has increased. The ten-path minimum also covers a previous count of zero.

Check the latest report at each tick. A suppressed spike that recedes before the floor does not earn
an early repeat. It still counts as a change under Amendment A. An early repeat starts the ordinary
clock again. Keep the last early time separately, use saturating elapsed times and compare counts in
a wider integer type. Clear both clocks on clearing or forgetting. A new leader's immediate copy
consumes neither interval. All other Amendment A behaviour stays, including freshness, recipients,
the bounded sample, the off switch and the window.

### Delivery and attribution

Today `agora-hub/src/hub/held_notices.rs` sends a direct `MeshPost` from `hub/workspace` with
`node_notice` empty. The node's `uplink_client.rs` takes the ordinary `deliver_remote_linked`
path. Local delivery uses `deliver_remote` with the same sender in `daemon/workers.rs`.
In `agora-mesh/src/broker.rs` the item becomes a `message`. It counts as unread and is eligible
for a direct wake under the recipient's rules. A `presence` item stays in the inbox but is excluded
from that unread count and wake.

For option 3, keep the same post and sender. Apply the presence unread and wake rules to these
reports at the receiving broker, including first notices and handovers. Identify them by the
reserved hub origin and workspace sender together, never by body or sender name alone. Keep the
item visible to both inbox tools with the usual cursors. An already waiting reader can still receive
it. Leave ordinary messages and presence events alone. Older nodes keep today's wake behaviour.

`WorkspaceHeldChanged` (`schema/agora/v1/events.proto`) names the folder's running agents at
observation time and samples at most ten paths. It has no path-to-agent mapping or author.
An empty list says nobody ran there at that observation. A nonempty one cannot say who touched
a path, or even whether any agent did. Keep decision 6. A running leader can still receive the
report with an empty list. With neither leader nor fallback agent, only the window shows the state.

### Acceptance checks if approved

- With a fake clock and default T, 33 → 45 → 56 within 15 minutes gives one notice. Check 33 → 65
  versus 66, 1 → 2 versus 11, and ahead-only growth just before and exactly at T/2.
- After an early repeat, double again and increase ahead. Neither bypasses the common cooldown.
  At T the ordinary reminder wins once. Test a receding spike, clock rollback and large counts.
- Repeat Amendment A's T and 4T boundaries, clearing, forgetting, stale reports and a handover
  during cooldown. Exercise both delivery paths with empty and nonempty agent lists.
- Check mixed inbox pages, a pending wait and an idle recipient. A workspace report alone adds no
  unread count or wake. A real direct message still does, including one from a non-hub agent
  named `workspace`. No skipped item, duplicate delivery or invented author.
