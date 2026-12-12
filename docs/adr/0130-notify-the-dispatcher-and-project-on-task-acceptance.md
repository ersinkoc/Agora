# 0130. Notify the dispatcher and project on task acceptance
Status: Accepted
Date: 2026-11-27
Accepted: 2026-11-27 (maintainer approval in chat).

## Context

ADR-0125 commits a person's acceptance of a report on a shared board. ADR-0127 shows it to the hub owner.
ADR-0128 delivers it to a verified cross-machine helper's parent run. M8.2 also calls for telling the
person who gave the task to the agent and the project's channel. The hub authenticates the person who
makes a dispatch request. A node's `TaskDispatched.by_user` on its own cannot establish that person's
identity or that dispatch still accounts for the claim that produced the report.

## Decision

1. Offer two independent owner settings per Review-enabled shared project, both off by default.
   One enables notices to the authenticated person who dispatched the accepted work. The other enables
   notices to the project's designated channel. The hub checks current board access for both destinations
   and current channel access for readers of that channel. Channel notices carry the task, accepted
   revision and time, without the dispatcher or reviewer's identity. The dispatcher can open the
   report through the existing board action if their current access permits it. Reports, paths and
   references stay behind that action.
2. When a capable node processes a shared-board dispatch, carry a hub-issued opaque dispatch reference
   on the routed request and through the authenticated board claim. Bind the reference to the
   authenticated person, project, task, target node, target run and one attempted dispatch. The hub
   consumes the reference with the successful claim and stores the resulting claim identity. Record
   verified dispatch provenance only after a matching successful result from that route. If the report
   arrives first, its claim binding may be resolved when that result arrives. Acceptance only uses
   provenance verified at commit time. A missing result can omit the personal notice. A node event is
   never a substitute for the matching claim and result.
3. Bind each report to the claim that produced it. An ordinary claim, handoff to another run, return to
   Backlog or a replacement run cannot inherit a person's dispatch provenance. Reattaching the same
   run without changing the claim preserves it. Legacy dispatches without the new reference continue
   through the existing path and can produce channel notices where enabled. They carry no verified
   personal recipient.
4. Commit the notice with the accepted revision and its board events. Use one stable ID per project,
   task, report revision and destination. An identical acceptance retry never creates a second notice.
   Keep at most 50 personal notices per recipient and 50 channel notices per project, with a hub-wide
   limit of 10,000 rows and a 30-day expiry. Eviction and expiry never modify the board. A person who
   signs back in can read retained notices only while they still have access. Read access is checked
   again for each page and after a change in role or grants.
5. Deliver channel notices as hub-authored structured items in the project's designated channel.
   Show them in the web channel and expose a bounded, capability-gated read through the authenticated
   project board for eligible agents. Both paths apply the same channel access check. The owner must
   select an existing channel. If that channel disappears, the hub pauses channel notices until the
   owner selects one again. The notices do not enqueue inbox messages, wake a run or submit input.
   Parent inbox delivery remains governed by ADR-0128.
6. Add optional dispatch and claim metadata, a capability for correlating the reference across the
   hub and node, and scoped notice settings, read and change messages for clients. A change can tell
   an entitled client to refresh its bounded page. An older client can ignore notices and still receive
   the normal board updates. These additions require separate schema approval.

## Alternatives

- Use the dispatcher named by the node event. That makes a routing observation an identity assertion
  and cannot distinguish a reassigned task from the original dispatch.
- Fan out a normal message into all inboxes. That couples an acceptance to the size of the project
  and can wake agents that did not request the outcome.
- Show all outcomes only in the owner window. That leaves the dispatcher and channel without a
  scoped, reconnectable record.

## Consequences

The hub owns recipient identity, scope and deduplication. The node's dispatch path gains one correlation
reference. Retention bounds the additional state. A successful review remains visible on the board even
when a notice expires or a legacy dispatch has no verified dispatcher.

## Verification

Use two nodes with fake agents, an owner, a member who can dispatch and a second project. Exercise a
forged dispatcher, a mismatched dispatch result, both report/result orders, a handoff and reattachment,
identical retries and a crash around acceptance. Check that a disconnected dispatcher can recover the
notice after signing in, that a revoked member loses read access, and that an older node and window
keep the existing board behavior. Test expiry and all three row limits. Append protocol fixtures.

## Amendment A (2026-11-28, maintainer approval in chat): existing channels and where notices live

- **An existing channel** is a `#name` (`#` plus 1 to 32 of `[a-z0-9_-]`) that has had at least one message in the project; the settings
  form offers those from the hub's recent Team chat. Channels have no lifecycle today (nothing deletes one), so decision 5's pause when
  the channel disappears applies once channels get one.
- **Notices live in a hub table, not the event log** (agora-ac's review of the shape): decision 4's row limits, expiry, eviction and
  access checked at each read need rows that can really be removed. The event stream carries only a content-free, project-scoped hint,
  `ProjectNoticesChanged { project_id }` (hub only, arm 98), after which an entitled window reads `ProjectNoticesPage` (commands 134 to
  136, results 47 and 48). Channel access is project access today.
- Settings are hub-side state, unsigned (they widen nothing on a node); while Review is off or the project is not shared they are kept
  and no notice is written, and the settings read says why.

## Amendment B (2026-11-29, schema approved by the maintainer in chat): the exact shape of the dispatcher half (decisions 2, 3 and 6)

Decision 6 asks for separate schema approval of the dispatcher half; this is the shape it was given for (agora-ac reviewed it first).

**Messages** (append-only; every new field is empty or absent from an older side, which keeps today's behaviour):

- `TaskDispatch.dispatch_ref = 5` (bytes, 16 to 32): written by the hub when it routes a person's dispatch to a node that announced the
  capability below; a client's own value is replaced, and none is written for an older node. Opaque to the node.
- `BoardCall.dispatch_ref = 8` (bytes): set by the node only on the `task_claim` it makes while handling a `TaskDispatch` that carried a
  reference, with `from_run_id` (6) set to the claiming run. Never taken from an agent's arguments; ignored for every other tool.
- `PersonalNoticesPage` (command 140: `after_created_ms = 1`, `after_notice_id = 2`, `limit = 3`, 1 to 50) answered by
  `PersonalNoticesPageResult` (result 50: `repeated PersonalNotice notices = 1`, `bool more = 2`). `PersonalNotice`: `notice_id = 1`,
  `project_id = 2`, `task_id = 3`, `report_revision = 4`, `accepted_ms = 5`, `created_ms = 6`. The signed-in person's own notices only,
  oldest first after the cursor; a notice of a project the person can no longer read is left out of every page (access checked per page).
  No reviewer identity.
- `PersonalNoticesChanged {}` (event arm 101, hub only, no fields): admitted by scope only to the recipient's own sessions (as preview
  events reach only their opener), after which that window reads its personal page. `ProjectNoticesChanged` stays owner-only, so nobody
  else learns that something was accepted, and a member who dispatched still hears of their own notice (review of the shape).
- **Capability** `task.dispatch_ref.v1`: a node announces that it carries the reference into its claim; the hub writes a reference only
  for such a node. `ProjectNoticesSettings.dispatcher` (field 2, already there) turns the personal notices on per project.

**Hub rules** (not schema, stated for the review):

- A reference is 16 to 32 random bytes from the hub (unguessable, so its lookup needs no constant-time compare), held in the hub's memory
  only: a hub restart loses one not yet consumed, and that dispatch goes on as a legacy one.
- A reference is bound when issued to the authenticated person, the project, the task, the target node and agent, and one attempt. A
  dispatch always names its agent: starting a new agent for a task is an `AgentStart` and then a `TaskDispatch` naming the agent it started
  (`apps/web/src/net/give.ts`), so the reference is issued with that agent known. It
  is written where `prepare_dispatch` (`dispatch.rs`) already writes `by_user`, lasts until that routed request is answered or given up
  (a later claim cannot use it), and is consumed once, by the successful `task_claim` of that node for that agent and task, which
  then records the claim's identity with the run of `from_run_id` and the person as its *pending* provenance. The hub checks
  `from_run_id` against its own view: it must be the claiming agent's current run on that node (as `task_take_next` does, ADR-0131); an
  unknown or stale run makes the dispatch a legacy one, so the node's word alone never names the run the provenance sits on.
- **The reference never leaves the hub → node → hub path:** not in the node's `TaskDispatched` event (the event log is readable), the
  prompt, the agent's arguments or environment, or any log or audit row.
- The provenance is *verified* only when the matching `TaskDispatchResult` comes back on that route (either order: a report that comes
  first waits for it). A failed or missing result leaves it unverified, and acceptance then writes no personal notice.
- Decision 3: the provenance belongs to that claim only. A handoff to another run, a return to Backlog, a new claim or a replacement run
  drop it; a reattachment of the same run without a new claim keeps it.
- A wrong, expired, reused or foreign reference never fails the claim: the dispatch goes on as a legacy one (no personal notice), and the
  hub keeps a counter of refused references in its diagnostics.
- At acceptance, with `dispatcher` on and verified provenance, the hub writes one personal row (stable id per project, task, report
  revision and recipient; decision 4's limits: 50 per recipient, the shared 10,000-row cap and 30-day expiry), in the same transaction as
  the accepted revision.

**Tests to append:** fixtures for the new fields and messages; the reference absent from `TaskDispatched`, the prompt and the logs; a
member's window hearing `PersonalNoticesChanged` for their own notice and nobody else's; a stale or unknown `from_run_id`; a forged reference, a reference from another person, node or task, a
reused one, both report/result orders, a handoff, a return to Backlog and a reattachment, identical retries, an older node (no
capability, legacy dispatch), and a member who loses access no longer reading their notices.

## Status of the build

Step 1, channel notices at the hub: built (2026-11-28). Schema (Amendment A's messages, fixtures). `crates/agora-hub/src/project_notice.rs`:
the owner's settings (`#` and 1 to 32 of `[a-z0-9_-]`, kept while Review is off, with `active` and `inactive_reason` in the read), the
notice kept in the acceptance's own transaction (`Hub::task_review_decide`, a settings row keyed by the stable notice id, so a retry
adds none) with the hint `ProjectNoticesChanged`, pruning after it (30 days, 50 per project channel, 10,000 on the hub; never the board),
and the page (oldest first after the cursor, at most 50, expired ones left out). A notice key holds the start of the SHA-256 of the project id, and every read keeps only the project's own
rows, so a project whose id starts with another's never sees its notices (agora-ac's review of e0300a93); a project no longer shared
writes none (`not_shared`). Notice settings remain the unscoped owner's. Tests include `project_notice.rs`,
`an_accepted_report_leaves_one_channel_notice_and_a_hint`, and `notice_and_pickup_settings_are_the_owners_at_the_hub`.

Step 2, the owner's window: built (2026-11-28). `apps/web/src/net/notices.ts` reads every Review-enabled project's notices on each
connection and re-reads a project from the start after its `ProjectNoticesChanged` (folded into `View.noticeHints`, the hub's only), one
project at a time, an older answer never replacing a newer one, and stops asking after a refusal until the next connection. The rows
sit among the messages in Team chat (`TeamChat.tsx`: the channel, "task accepted", the
board's task title as plain text, the project; no dispatcher or reviewer, nothing to open, nothing that wakes anyone). The board card of a
Review-enabled project offers the channel (`BoardNotices.tsx`): Nowhere, or a `#name` the project's own agents wrote to in the window's
recent messages (`projectChannels`; a copy only a third machine vouches for does not count), the saved channel always kept, `dispatcher`
sent back as read, changes only while the link is live, and why notices are paused. The member read path uses the same page in step 4.
Tests are in `net/notices.test.tsx`. Agents' reads need their own approved messages.

Step 3, the dispatcher half (Amendment B): built (2026-11-29). Schema: `TaskDispatch.dispatch_ref` (5), `BoardCall.dispatch_ref` (8),
`PersonalNoticesPage` (140) and its result (50), `PersonalNoticesChanged` (event arm 101), `task.dispatch_ref.v1` on both sides.
The hub (`dispatch_ref.rs`, `Hub::issue_dispatch_ref`, `dispatch_answered`, `dispatch_provenance`, `dispatcher_of`) writes 24 random bytes into a
person's dispatch to a capable node, kept in memory for 10 minutes at most (1,024 at once), never in an event, log or audit row; a client's
own value is cleared. The node (`MeshServer::dispatch_claim`, `RemoteLink::claim_dispatched`) carries it only into the shared board's
`task_claim`, with the agent's run. A claim whose reference fits (person's dispatch of this task to this agent of this node, unused, and the
run the agent's current one in the hub's view) records the provenance in the claim's own transaction; the node's `TaskDispatchResult`
verifies it, and a refusal, a lost node or a timeout drops it. A task whose owner becomes another agent or none, a returned report and an
acceptance forget it. At acceptance, with `dispatcher` on and verified provenance naming the task's owner and that agent's current run,
the hub keeps a `PersonalNotice` row (stable id per project, task, revision and recipient; 50 per person; 10,000 rows on the hub with the
channel notices; 30 days) and raises the person's hint, which each of their windows sends as `PersonalNoticesChanged` at the log position
it is at (never through the log). `PersonalNoticesPage` is answered for every role, the person's own rows only, each of a project they can
read now. The window reads its page on connecting and after each hint (`usePersonalNotices`), shows the rows in Team chat as "A task you
gave · task accepted", and the board card offers the owner the switch. Tests: `dispatch_ref.rs`, `hub.rs`
`a_dispatchers_notice_comes_only_from_a_verified_claim_of_their_own_dispatch` (a forged reference, the wrong run, a failed dispatch, a
returned report, another person, a lost grant), `mesh_server.rs` `a_dispatch_claims_with_the_hubs_reference_and_the_run_and_nothing_else_carries_it`,
`agora-protocol/tests/dispatch_ref.rs`, `net/personalNotices.test.ts`, `net/notices.test.tsx`. End to end (2026-11-29):
`crates/agora/tests/hub_dial.rs` `a_task_the_owner_gives_through_the_hub_comes_back_to_them_as_their_notice_when_accepted`: a real hub,
two nodes sharing the project, a supervised agent; the owner turns the dispatcher's notices on, gives a task through the hub, the agent
reports, the owner accepts, and the owner's `PersonalNoticesPage` holds that task, with `PersonalNoticesChanged` pushed to their window;
a task the agent claimed by itself and that was accepted the same way adds none.

Step 4, member windows (t-4724). A member can page notices for a shared project they hold on a machine, the same scope as the shared
board under ADR-0049 Amendment B. The hub checks the grant for every page and sends hints only for the shared boards in a member's
subscription. A changed grant ends the connection so the next snapshot and read use the new scope. Web and terminal clients read
the projects in their scoped snapshots and discard rows when a project leaves the view or the link closes. A project notice carries
only the accepted-task reference, channel and times. The task title comes from the visible board, and reports are read through the
board's own access check.

Step 5, a leader's give (t-6239, the maintainer's decision 13 (a), 2026-12-11). A leader's `task_give` on a shared board (ADR-0155
slice 2, t-2128 S7c) now carries a reference too, so the owner who granted the leader hears when that work is accepted. The hub mints it
in `leader_give` only when the target's machine agreed on `task.dispatch_ref.v1` and the hub knows who set the grant in force
(`granted_by`, at that grant's version); its person is that owner, and it is bound to the leader's key and the grant's version
(`DispatchRefs::issue_give`). At the target's claim, under the hub's lock, the grant must still be the one in force for that leader,
unexpired and carrying `give` (`leader_grant_allows`); a grant renewed, expired or ended (the leader removed) by then makes the reference
count for nothing, and the claim stands as a legacy one with no provenance and no line. A claim that holds records the provenance with
`by_leader`, and the hub's `Dispatched` history line names the leader in its text (`leader:<node>/<agent>`, as a leader's hand-on does),
with the owner as its person; the window shows "By ‹leader›, with your permission" for it. `carry_leader_give` settles the reference
as a person's dispatch is settled: verified only by the target's done answer, dropped on its refusal, a lost machine or a link that
could not take it. At acceptance the owner's `PersonalNotice` carries `by_leader` (field 7, t-6239's part of the 2026-12-11 schema
step), and Team chat says "A task your leader gave". The node is unchanged: a carried give goes through the same dispatch path, which
already carries `dispatch_ref` into its claim. Tests: `hub/task_give.rs`
`a_leaders_accepted_give_tells_the_owner_who_set_the_grant_it_was_given_under`, `net/personalNotices.test.ts`,
`components/boardTaskDetails.test.tsx`.

## Amendment C (Accepted 2026-12-12): an agent reads its project's channel notices

Status: Accepted 2026-12-12 (the maintainer, 2026-12-12: "11 öneriyi de kabul ediyorum"); proposed by agent-225 at agent-224's request (M8.2's last open point).
Built 2026-12-12 (t-6547): the word `handshake::BOARD_PROJECT_NOTICES_V1`; `agora_mesh::mcp::project_notices_tool`; the node's
`mesh_server::replies::notices_reply` (offered with the plan-limit tools, under `mesh.remote`; the hub's agreement kept per link and
cleared on disconnect); the hub's `hub/agent_notices.rs` (`Hub::project_notices_call`) over `project_notice::agent_page`. An `after`
the project does not hold, another project's id included, starts the page at the oldest kept. Decision 2's "a faster call answers the same page" holds for a call that asks the same `after`
and `limit`; one that asks for another page within the second is refused `mesh.rate_limited` (agent-224's review; the code keeps its contract, no parameter: the wait is under a second),
so a fast pager is never given the first page again as if it were the next. Tests: hub
`an_agent_reads_its_own_projects_notices_paged_bounded_and_only_for_its_run`, node
`project_notices_go_to_a_hub_that_agreed_for_the_callers_project_and_run`, `agora` `manualcmd`.

### Context

Decision 5 promised "a bounded, capability-gated read through the authenticated project board for eligible agents", and step 2 left it
out: "Agents' reads need their own approved messages". Agents call the shared board through `BoardCall { tool, arguments_json }` and
get `BoardResult { result_json, is_error }`, so a read needs no new protobuf message: a tool name, its JSON, and a capability word.

### Decision (proposed)

1. **The tool** (`docs/specs/mesh-tools.md`): `project_notices { after?: string, limit?: integer }`. It reads the calling agent's own
   project only: the node fills `BoardCall.project_id` from the agent's registration and `from_agent` and `from_run_id` from the call,
   never from the arguments, which name no project. `after` is the last `notice_id` the agent read (the page starts after it); `limit`
   is 1 to 20 (10 when absent). The answer is `{ "notices": [ { "notice_id", "task_id", "accepted_ms", "channel" } ], "more": bool }`,
   oldest first, plus `"inactive_reason"` (`review_off`, `not_shared`, `no_channel`) when the project writes no notices now.
2. **Bounded.** At most 20 notices a page, only notices of the last 7 days (the hub keeps them 30), and at most one call a second per
   run (a faster call answers the same page as the last one). The hub answers from the same store and the same page as a window's
   `ProjectNoticesPage`, with the same channel check: the calling agent's machine must hold a folder of the shared project, as for
   every `BoardCall`.
3. **Read-only, no wake.** Reading changes nothing: no read mark, no inbox item, no wake, no typed input. A notice still never
   enqueues a message (decision 5).
4. **Untrusted data.** A notice carries no free text: only ids, a time and the channel's name. An agent that reads the accepted task
   through `task_list` gets its title and report as it gets any board text, as data and not instructions (mesh rules); the tool's
   description says so.
5. **Capability** `board.project_notices.v1` on the hub/node link, offered by a node with a mesh and agreed by a hub that answers the
   tool. On any other link the node answers the tool `protocol.capability_missing` with that capability, and never sends the call.

### Schema

- The capability word in `agora_protocol::handshake`, the tool's contract in `docs/specs/mesh-tools.md` and `docs/specs/protocol.md`
  (`BoardCall`'s tools); no new message or field. The word was checked free on `main` at the commit of this note.

