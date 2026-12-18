# 0156. A project can show its agents the plan limits it runs on, and a task is handed on at a checkpoint
Status: Accepted
Date: 2026-12-05

Builds on ADR-0091 (plan limits from the tool's own output), ADR-0134 and ADR-0149 (accounts on the node, the default login), ADR-0148
(people shape the board, `claim_revision`, task history), ADR-0155 (leader, roles, the A grant), ADR-0095 (Give), ADR-0131 (idle pickup),
ADR-0020 and ADR-0041 (signed approvals) and ADR-0061 (devices a node trusts). It **amends** ADR-0091 and ADR-0149 where decision 11 says,
only for a project whose owner turns it on and only on machines whose own policy allows it.

Accepted 2026-12-05 by the maintainer (in the person's panel, to agent-189: "Üç dilimi ve şemalarını onayla"): all three slices and
their additive schema, with the recommended answer to each open question. The implementation notes at the end are agent-113's
review, carried into the build within that scope.

Origin: the maintainer, 2026-12-05 (t-2130, through the lead agent-189): agents should know the usable subscription capacity across a
project's machines, so that a leader can choose where work goes and the work can go on when a quota runs out. First read-only advice;
moving work gets its own grant and acceptance cases. No tokens, emails, provider identity or live account use.

## Context

What ships today (main, 2026-12-05):

- **The observation.** `AgentQuotaObserved { node_id, tool, window, used_percent, resets_at_ms, source, observed_at_ms }`
  (`schema/agora/v1/events.proto:396-411`), window `five_hour`, `seven_day` or `minutes:<n>`. No account, plan, price or provider id,
  by an allow-list (ADR-0091 :31-32).
- **Two sources.**
  - Claude Code's status line runs `agora agent statusline` inside the run, which reports over that run's own socket (`agora/report_quota`,
    `crates/agora-node/src/supervisor/report.rs` `report_quota`). The node knows which run reported, and that run's account from its
    launch (`launched_accounts`, the same file).
  - Codex's `[quota]` mapping reads `payload.rate_limits` from the rollout files under the node's own home (`manifests/agents/codex.toml`,
    `crates/agora-node/src/usage_files.rs`, one `home`). An account the node launched in its own root (ADR-0134 Amendment A) is not read
    there, so a file reading is the machine's default login. The mapping was written from community sources and is not checked on a
    real file yet (`codex.toml` comment).
  - **Evidence boundary on Windows (t-823, open).** The Windows status-line path (Git Bash or PowerShell, chained to the person's own
    line) is checked without any account: `crates/agora/tests/statusline_shells.rs` from a folder named with spaces, `'`, `&` and the
    typographic quotes, in Git Bash, Windows PowerShell 5.1 and PowerShell 7 (2d2df3f63, a41eb0bc8; WHITE run 2026-12-05). One real
    Claude Code reply on Windows has not been observed yet, so no real Windows plan reading has reached a hub. Until it has, this ADR's
    view treats a Windows machine like any other and claims nothing more for it.
- **Kept and shown.** The hub keeps the newest observation per (machine, tool, window), at most 64 per machine, in memory, and replays it
  to a window that connects (`crates/agora-hub/src/projection.rs`). A project-scoped window never gets one (`crates/agora-hub/src/scope.rs`,
  `Body::AgentQuotaObserved(_) => false`: "a plan limit is the whole machine's use, not a project's"). The mesh has no quota tool.
- **States.** The window classifies `fresh`, `stale` (older than the window is long) and `reset` (its reset time passed: the old percent is
  not shown); nothing observed is `unknown` (`apps/web/src/net/quota.ts` `classify`). There is no "exhausted" state, and Claude Code
  reports only after a model response, so 100 % may never be seen.
- **Attribution is not decided.** ADR-0149 (:40-44) keeps observations machine- and tool-scoped and says that tying one to a login needs
  verified provenance and its own decision.
- **Moving a task.** `claim_revision` already guards Take back (`TaskTakeBack`, the hub's `task_history.rs`) and a dispatch replacement
  (`replace_claim_revision`, `boards.rs`). Today's `handoff` posts its message and then releases and claims while ignoring both results
  (`crates/agora-mesh/src/broker.rs`, `let _ = rec.task.release(from); let _ = rec.task.claim(&target);`), so it is not a safe base for an
  automatic move. ADR-0155's transactional `task_give` (slice 2, t-2128) has not landed.
- **The case that matters most.** An agent whose plan is used up gets no model turn. It cannot summarise, commit, release its leases or
  call a mesh tool. While its process runs, its node keeps renewing its leases (a shared-board lease of 30 s or more is renewed while
  the holder runs). Uncommitted work in its checkout cannot cross machines.

## Decision

1. **Off unless two parties turn it on.**
   - The project's owner turns on `quota.share` for one project with a signed project setting (the same signature path as ADR-0155's team
     settings). It is off by default.
   - Each machine's own policy decides whether its observations go into any project view: `quota.share_to_projects = false | true`,
     default `false`. The hub cannot widen it (ADR-0020). A machine with the key off shows as `unknown` (`not_shared`) in the project's
     view, never as free.
   - Turning either off removes that machine's rows from the next view; nothing already sent is recalled, and nothing is stored for a
     project.

2. **What a project's view holds.** Per machine in the project (one that has the project's folder or one of its agents), per agent kind
   that reports limits, per window:
   - `state` (decision 4), `resets_at_ms`, `observed_at_ms` and the hub's `now_ms`, so an agent can judge age without trusting its own clock;
   - `level`: `ok` below 80 %, `low` from 80 %, `critical` from 95 % (the window's existing thresholds, `quota.ts`); the exact percent only
     if the owner chose it (open question 1);
   - `group`: the owner's quota group label (decision 3), or `none`;
   - `attribution`: `run` (a status-line report from a run the machine launched, mapped by the machine to its route), `default_login`
     (a reading the machine can show belongs to its default login), or `mixed` (decision 5).
   Never: an account id, an account label, an email, a provider organisation, a plan name, a credential or path, or which other projects
   used the machine. The view is recomputed from the hub's memory on each call; the hub stores no project copy.

3. **A quota group is the owner's statement, not Agora's finding.**
   - The owner may name a group for (machine, kind, account or default login), for example `team-max`, in the window or the CLI, signed
     like any owner setting. A group name follows the share name rule (`[a-z0-9-]`, at most 64), so an email or a display name cannot be
     typed into it. The signed mapping is sent to that machine, and **the machine** applies it to its own verified readings (decision 5):
     only the group label leaves the machine for a project view, never the account id or label. The label is shown to the project.
   - Machines in one group are one bucket, combined cautiously, window by window:
     - each window (`five_hour`, `seven_day`, `minutes:<n>`) is judged on its own, and the route takes the worst of its windows: a fresh
       `five_hour` does not hide an exhausted or `critical` `seven_day`;
     - an `exhausted` or `critical` reading stays the group's state until its reset time passes or a reading from any member that is
       **newer** and lower arrives; an older low reading from another member never clears it, whatever order the hub received them in;
     - a reading that is `unknown` (stale, invalid) or `reset` never counts as free capacity for the group; with no fresh reading the group
       is `reset` (if a reset time passed) or `unknown`, never `fresh`;
     - the result always names the reading it came from: the member machine, the window, its observation time, and the reason (for
       example `critical: seven_day observed 12 min ago on machine A, resets in 3 days`). The reason carries the level, never a percent,
       unless the owner chose the exact percent (open question 1). The window, the CLI and the mesh show that reason, not only the state.
     An exhausted group excludes every member.
   - A machine with no group is `coupling unknown`. Advice never ranks it as independent capacity: it is shown, with its own state, below
     every grouped candidate whose state is known, and its reason says the coupling is unknown.
   - Agora never derives a group from private fields (an email, an organisation, a token, a login output). Two machines are in one group
     only because the owner said so.

4. **States and levels, kept apart.**
   - The project view has four states: `fresh`, `exhausted`, `reset` and `unknown`. `fresh` and `reset` keep the window's meaning
     (`quota.ts` `classify`); `reset` is "the reset time passed, not observed since".
   - A `fresh` reading has a level: `ok` below 80 %, `low` from 80 %, `critical` from 95 % (the window's existing thresholds). `critical`
     means little capacity left, not none: Claude Code reports only after a response, so a run can stop at 96 % and never report more.
   - `exhausted` is its own state and must be verified from the tool's own output: the newest reading in that window says 100 % and its
     reset time has not passed. It ends at the reset time (then `reset`) or with a newer lower reading. Agora does not read refusals and
     never calls a 95 % reading exhausted.
   - `unknown`, always with a reason: `never_observed`, `stale` (older than the window is long; the window's own `stale`), `invalid` (an
     observation the hub could not classify, such as one with no window length), or `not_shared` (decision 1). An agent never sees an old
     percentage as if it were current. The owner's own Usage panel keeps showing `stale` as today.
   - Only a `fresh` reading that is not `exhausted` makes a route a **ready** candidate. `reset`, `unknown` and `exhausted` routes are
     listed, with their reason, and never ranked among the ready ones.

5. **Attribution happens on the machine, and only from evidence (the attribution decision ADR-0149 :40-44 asked for).**
   - ADR-0091's published `AgentQuotaObserved` stays exactly as it is, and so does its rule that no account id is in it or forwarded. No
     raw account id goes into any project view, event or notice.
   - **A status-line reading** arrives on the socket of one run the machine launched; the machine knows the account it launched that run
     with (or the default login). It looks that account up in the owner's signed group mapping (decision 3) and, for the project view,
     sends only the group label (or its own machine and kind when the account has no group) with the reading's window, level, times and
     `attribution: run`. Residual: a login changed inside a running tool is not seen; the reading then counts for the account the run was
     launched with.
   - **A file reading** (Codex today, from the node's own home) counts for the default login only with evidence: the machine has no named
     account for that kind, or every run of that kind it launched since the file's session began used the default login. Otherwise it is
     `mixed`.
   - `mixed` and readings that no rule above ties to one account are `coupling unknown` (decision 3) and never ready.

6. **Routes the project may use: the owner's allow-list.** A **route** is an opaque, owner-approved name: one (group, kind), or a machine's
   own (machine, kind) entry for an account or default login it maps there; the project sees the name, never the account. The owner
   lists, per project, the routes its work may run on (`quota.routes`, signed with `quota.share`; empty means only the routes its running
   agents already use). A route outside the list is never advised, whatever its plan state.
   Listing a route allows nothing by itself. Who may start what stays exactly as today:
   - choosing an account at a start is the owner's alone, from a device marked as the owner's (ADR-0134 decision 4, K17); a member's
     start naming an account is refused by the hub;
   - an agent's `agent_start` asks the person, who sees the kind, folder, settings and prompt and decides; it cannot name an account;
   - a leader's ADR-0155 grant never carries starting or stopping an agent (its decision 3): the leader asks with `agent_start`, and the
     person approves as above;
   - the target machine's own policy (confinement, skip-permissions, kinds allowed) applies to every start, whoever asked.
   A route marked `would start` in the advice therefore means "the owner could start this kind there", not "an agent may". No route
   carries the account's id or label to the project.

7. **Three things shown apart, then the advice that joins them.** A mesh tool, a CLI command and a window panel show, for the caller's
   project, three separate lists, so that no one reads one for another:
   - **observed plan limits** (decision 2): per route, the state, level and observation age;
   - **routes allowed** (decision 6): which routes the project may use, and which of them a machine of the project can start a kind on;
   - **live agents that can be chosen**: the project's running agents with their machine, kind, ADR-0155 role, checkout and state, and
     whether the caller's side may give them a task today (same project; ADR-0155's `team.leader_give` for the machine; for a person,
     their own grant).
   **Where a task could go** (read only) joins them for one task: each candidate is a live agent, or an allowed route marked `would start`,
   with its machine and checkout (same checkout as the holder, another checkout on the same machine, or another machine), the kind or
   ADR-0155 role the caller asks for (optional `kind` and `role` in the call) and whether it matches, its access, its plan state, and the
   paths the current holder still leases with their expiry. Only ready candidates (decision 4) are ranked, and the ranking only orders
   them: same checkout first (uncommitted work does not cross machines), then a known group by level (`ok`, `low`, `critical`), then
   fresher observations, then `coupling unknown`. Listed apart and not ranked, each with its reason: `reset`, `unknown` and `exhausted`
   routes, and the same group as an exhausted holder. Excluded, each with its reason: a route not allowed, no checkout and no machine that
   can start the kind, or no access. The advice moves nothing, starts nothing, sends no prompt and grants nothing; it is recomputed on
   each call.

8. **Agents are told when it changes, and only the ones it concerns.** Besides asking (`quota_status`, decision 7), an agent gets a mesh
   notice only when a route's **state** or **level** changes (to or from `exhausted`, `reset` or `unknown`, or between `ok`, `low` and
   `critical`), never for a percent that moves within a level. It goes only to the agents that hold a claimed task of the project and
   run on that route, and to the project's active leader (ADR-0155). The notice comes from the hub, not from an agent (`provenance` says
   so), with `kind` `quota_changed`, and holds only the route's name, kind, window, new state and level, its reason (no percent in the
   default coarse view), and `resets_at_ms`. At most one notice per route and window every five minutes; a change that flips back inside
   that time sends nothing. Like every message it is information: it grants nothing and asks nothing of the agent beyond what decision 9
   says.

9. **A task is handed on at a checkpoint (the contract; built only after decision 10's grant is accepted).**
   - **Checkpoint, prompted early.** The holder's decision 8 notice for `low` is the moment to checkpoint: commit or write what stands and
     record it on the task (below); `task_complete` is not used. A holder that is already exhausted cannot do this; the rest of the contract
     never depends on it.
   - **Checkpoint record.** On the task: the holder's last summary and refs (commits, pushed branch, paths), the `claim_revision` it was
     written at, and whether the holder's leases were released. Written by the holder when it can; otherwise empty.
   - **Verifiable and reachable.** A checkpoint counts only when the target's machine has checked, before the transfer, that each commit
     or branch it names exists in a checkout the target can use (fetched from the project's remote), and the holder's leases on the paths
     the task names are released. The hub records that check with the checkpoint.
   - **Transfer.** A hub transaction on the shared board, named by a transfer id: it compares the `claim_revision`, ends the holder's
     claim, claims for the target, records the checkpoint ref in the task's history, and queues the target's dispatch prompt with the
     checkpoint as earlier notes outside the untrusted fence (as ADR-0148's Give to another agent does). A leader with decision 10's grant
     may transfer only a task whose checkpoint is verifiable and reachable and whose required leases are released. The same transfer id
     with the same content returns the first result; the same transfer id with different content is refused; a stale revision is refused
     with the current one; nothing is half moved. It builds on ADR-0155's `task_give`, not on today's `handoff`.
   - **The holder cannot yield** (exhausted, offline, or stuck), or the checkpoint is missing, unreachable or uncommitted: recovery is the
     owner's alone. The owner ends the claim with ADR-0148 Take back at the current `claim_revision`; a leader cannot force it. The
     holder's leases are ended by the holder's node when its run ends, or by the owner's explicit release in the window; a leader never
     releases another run's lease. The checkpoint is then only what the board already has (the last summary, refs, release reason, held
     paths); the target is told that the rest may be uncommitted on the source machine.
   - **What never moves:** the conversation or session file, the source's history, tokens, the account or its login, the source's uncommitted
     files. The target starts in its own checkout from the refs.

10. **Advice and action stay apart.** Slices 1 and 2 (below) only show. A leader moving a task on the plan state is a new ADR-0155 grant
   action, `move_on_quota`, never in the default action set, with its own acceptance cases; Agora moving a task by itself is not part of
   this ADR. A person's own Take back and Give keep working as today, with or without this view.

11. **What this changes in accepted ADRs, and only where `quota.share` and the machine's key are both on.**
   - ADR-0091 (`scope.rs`, "only an unscoped window"): that project's scoped windows and its agents get the project view of decision 2;
     every other scope stays as today, and the full machine view stays the owner's.
   - ADR-0091's `AgentQuotaObserved` and its no-account-id rule are unchanged; the project view is a new, additive message from the
     machine carrying only route names (decision 5).
   - ADR-0149 (attribution needs its own decision): this is that decision, made on the machine, for the two sources named in decision 5
     only.

## Surfaces

- **Mesh** (only listed when the project has `quota.share` on): `quota_status { }` returns decision 7's three lists for the caller's
  project, with `now_ms`; `task_route_advice { task_id, kind?, role? }` returns its candidates and exclusions. Both read only. The
  `quota_changed` notice arrives in `inbox` (decision 8). The `agora-mesh` skill (`docs/skills/agora-mesh/SKILL.md`) gains a short
  section when they ship.
- **CLI**: `agora quota show [--project ID]` (the owner's full view, or the project view); `agora quota group set MACHINE KIND
  [--account ID] GROUP` and `agora quota group clear ...` (owner, signed); `agora quota routes set PROJECT ROUTE...` (owner, signed);
  `agora task advice TASK_ID`.
- **Window**: the Usage panel's machine rows show the group label; a project's settings have **Share plan limits with this project's
  agents** (off), with the disclosure text of open question 3; the project's panel shows the three lists of decision 7 side by side; a
  task card's details show **Where it could go** with the reasons. Screens in both themes.

## Consequences

- An owner can let one project's agents plan around the plan limits of the machines it runs on, without any agent learning whose account it
  is.
- Turning it on shows those agents, and every member of that project, how much of each machine's plan is used, including use by the owner's
  other projects on those machines. The window says so before it is turned on.
- Schema slices, each additive and each needing the maintainer's approval:
  1. `QuotaGroupSet` / `QuotaGroupClear` (signed by the owner, delivered to the machine it names); a new node-to-hub
     `QuotaRouteObserved { route, kind, window, level, percent (only when the owner chose it), resets_at_ms, observed_at_ms, attribution }`
     beside the unchanged `AgentQuotaObserved`; the project settings `quota.share` and `quota.routes`.
  2. `ProjectQuotaView` request and reply; the mesh tools `quota_status` and `task_route_advice`; `TaskRouteAdvice` request and reply;
     the `quota_changed` notice.
  3. Later, with decision 10's grant: `TaskCheckpoint` on a task with its reachability check, `TaskTransfer { task_id, transfer_id,
     claim_revision, target }` and its result (including the refusal of a reused id with other content), and the `move_on_quota` grant
     action.
- Build order: decision 5's attribution and the groups (slice 1), then the read-only view and advice (slice 2), then, after a separate
  acceptance, the checkpoint transfer (slice 3). Decision 8's notice ships with slice 2. Slice 3 waits for ADR-0155's `task_give` (t-2128).
- Nothing reads a credential, calls a provider, or keeps a quota copy per project; the Codex mapping stays unverified until checked on a
  real file, and the view says `source: file` so an agent can weigh it.

## Alternatives considered

- **Detect a shared subscription** from the login probe (ADR-0149) or the account's files: rejected. It reads private fields and would be
  wrong for a team plan with per-seat limits.
- **Treat every machine as its own bucket**: rejected. One subscription on two machines would look like twice the capacity.
- **Move tasks automatically when a quota runs out**: rejected for now. It needs a checkpoint the exhausted holder cannot write; a person or
  a granted leader decides.
- **Base the move on today's `handoff`**: rejected; it ignores its release and claim results.

## Open questions (for the maintainer)

1. **Precision.** The project view carries the level (`ok`, `low`, `critical`) and times, not the exact percent (recommended); or the exact
   percent too.
2. **Who in the project sees it.** Every agent of the project (recommended, as the guide teaches all of them to plan); or only the leader's
   run (ADR-0155), which then tells the others.
3. **Member windows.** The project's member windows see the same view (recommended: an agent can always relay what it reads, so hiding
   it from members only hides it from people); or only the owner's windows and the agents.
4. **Thresholds.** `low` at 80 % and `critical` at 95 % (the window's existing levels), or owner-chosen per project. `exhausted` stays a
   verified 100 %.

## Acceptance flow (fake agents and fake reports, three machines, no real account)

Machines A and B are in group `team-max` (Claude Code, default login); machine C is in group `solo` (Claude Code). Machine D has Claude Code
with no group. `quota.share` is on for project P, `quota.routes` lists `team-max` and `solo`, and the machines' key is on, except on D
where it is off at first.

1. A fake run on A, holding task t-1 with a lease on `src/a.rs`, reports `five_hour` at 96 % with a reset in 2 h: `team-max` is `fresh`
   `critical` on A and on B (no report from B), not exhausted. It then reports 100 %: `team-max` is `exhausted`. `solo` is `unknown`
   (`never_observed`) on C, and D `unknown` (`not_shared`). The run on A and P's leader each get one notice per change (`critical`, then
   `exhausted`); no other agent gets one, and no reason text holds a percent.
2. A fake run on C reports 40 %. `quota_status` shows the three lists apart. `task_route_advice t-1`: C is a candidate (`fresh`, `ok`,
   another machine, `would start` or its running agent, access per `team.leader_give`); B is excluded (`same group exhausted`); the lease
   on `src/a.rs` is shown with its expiry.
3. D's key is turned on and D reports 10 %: D's route is not in `quota.routes`, so it is excluded (`route not allowed`). The owner adds
   it: D is listed after C, `coupling unknown`, never above a known group.
4. C's observation ages past five hours: C becomes `unknown` (`stale`), is shown without its old percent, and is not ranked.
5. A's reset time passes: A and B become `reset`, listed and not ranked; the holder on A and the leader get one notice. B is ready again
   with its next fresh reading. A percent that moves from 40 % to 45 % on C sends none.
6. A second account on B, mapped by the owner to `solo-b`, reports through a run launched with it; B sends `solo-b`, never the account.
   A Codex file reading on B, where a Codex run was launched with a named account, is `mixed` and not ready; on C, with no named Codex
   account, it counts for the default login.
7. No reply, event, notice, log line or mesh result in steps 1 to 6 contains an account id, an account label, an email or another
   project's name, and none in the default coarse view holds a percent (checked by scanning every captured byte for the fake accounts' ids
   and labels and for the reported percents).
8. Starting an agent for t-1 on C's other account goes through the person's start approval; a leader's request to start it there is
   refused.
9. (Slice 3, later) A's run cannot answer and its last commit is not pushed: the leader's transfer is refused (checkpoint not reachable);
   the owner takes t-1 back at its `claim_revision` and gives it to C. With a pushed commit that C's machine has fetched and A's leases
   released, the leader's transfer to C succeeds; the same transfer id with the same content returns the first result; the same id with
   another target is refused; a stale revision is refused with the current one; C's prompt carries the last summary and refs as earlier
   notes.

The fake agent emits status-line reports through the real `agora agent statusline` path, and a fixture Codex rollout file stands for the
file source.

## Implementation notes (2026-12-05, agent-113's review, within the accepted scope)

These narrow how the accepted decisions are built; none widens what an agent may see or do.

1. **Signatures.** `quota.share`, `quota.routes` and the quota groups are each signed by an owner device under a domain of their own,
   `agora-quota-share-v1` (covering the project, its routes and the group mapping), and the machine checks the signature before it maps
   or sends anything. A hub cannot widen them. (Decision 1 named ADR-0155's team settings, which are session-authenticated; only
   ADR-0155's grant is device-signed.)
2. **Leases.** "The holder's leases on the paths the task names" (decision 9) means the leases the holder's run holds, which the broker
   knows by run. No task field is added.
3. **The target's fetch.** The reachability check in decision 9 runs only under the target node's own policy, against the project's
   configured remote, with no credentials beyond those the checkout already uses. A failed fetch means "not reachable": no retry loop,
   and the leader's transfer is refused.
4. **Schema numbers.** The schema card (t-2154) fixes exact numbers after a conflict scan against main, t-2124 and the Proposed ADRs,
   starting after ADR-0155's (CommandRequest 192, CommandOk 87, Event 126).
5. **Threat model.** Slice 1 adds a row: cross-project usage shown to members and agents; a forged group mapping (closed by the owner's
   signature checked on the machine); a hub widening `quota.share` (closed by the machine's key); the `quota_changed` notice as untrusted
   data; and the transfer race (closed by `claim_revision` and the transfer id).
6. **Freshness for advice.** A route is ready (decision 4) only on a reading no older than one cap: one hour, or the reading's own
   window length when that is shorter (a `minutes:30` window: 30 minutes). There is no other exception. An older reading, in any window,
   is listed with the reason `aged` and its observation time, and never ranked. Residual, stated: use outside Agora (the person's own
   sessions) and a group member that never reports are invisible to the view.
7. **`critical` is the practical stop signal.** Claude Code may never report 100 %, so `exhausted` may rarely fire. Advice ranks a
   `critical` route last among the ready ones and its notice says little is left; it is still never called exhausted.
8. **A named account without a route is `mixed`.** The machine-and-kind fallback in decision 5 is for the default login only. A
   reading from a run launched with a named account that the owner has not mapped to a route is `mixed` (`coupling unknown`), never
   merged with the default login's route on the same machine.
9. **Provenance is pinned when a reading is observed.** The node fixes, at that moment, the run the reading came from, its verified
   source and the account it was launched with (or the default login as the node knows it then), and resolves the route from those.
   What waits in the node's queue is already a route; nothing is resolved again when it is sent, so a restart, a new run or a changed
   default login never moves a queued reading to another route. When the node sees a different default login, its readings are `mixed`
   until the owner confirms the default login's route again. The run, the account and the default login's identity stay on the node;
   only the opaque route leaves it.
10. **Slice 1 ties no reading to the default login** (t-2154 step 2c, Q-B, decided by agent-113 and agent-191 on 2026-12-05, fail-closed).
   The node has no identity of its default login to see a changed login with (note 9), so in slice 1 every default-login reading, a
   run's or a file's, is `mixed`, and only named accounts (ADR-0134) map to owner groups. The `default_login` attribution and the
   machine's own `(machine, kind)` entry wait for a node-side default-login identity (`agora_node::quota_routes::DEFAULT_LOGIN`).
   Residual: an agent the holder kept through a node restart has no recorded launch account on the new node, so its readings are
   `mixed` too.
11. **A hub never refuses a route reading** (t-2154 step 2c, Q-A, agent-113). Refusing a node's event ends its session, and the node sends
   it again on every redial, so the link would stall for good. Until the hub keeps route rows (step 3), it stores a node's
   `QuotaRouteObserved` blank: its number used, its body never stored or shown. The node sends route rows only while the connected hub's
   Welcome lists `usage.quota_routes.v1`, and queues none otherwise. Hubs of 0.3.56 refuse it; a row the node logged under an agreeing
   hub and then resends to such a hub is left to the node-side guard for gated arms (t-2547).
12. **The CLI as built** (t-2286, 2026-12-06). The decision's `agora quota routes set PROJECT ROUTE...` is built as
   `agora quota project PROJECT --share on|off [--route ROUTE]... [--no-routes]` (one signed setting carries both `quota.share` and
   `quota.routes`, so one command sets them together); `agora quota project PROJECT` reads them. With neither `--route` nor `--no-routes`
   the routes in force are read first and signed again, so turning sharing off and on never drops them (the read and the signed write
   are back to back, so only a sub-second race with another owner window remains). `agora quota group set|clear`
   is as decided. Like `agora team`, it runs on the hub's machine with the hub folder's token and signs with that machine's terminal key
   (`tui-device.p8`), which must be one of the owner's devices; turning sharing on prints decision 1's disclosure. `agora quota show`
   comes with slice 2's view.
13. **The window as built** (t-2286, 2026-12-06). **Plan limits…** in a project's ⋯ menu (the owner of the whole hub, while the hub
   offers `quota.share.v1`) opens **Share plan limits with this project's agents** (off by default) and the routes its work may use. Turning
   it on shows decision 1's disclosure before anything is saved; Save signs the whole setting with this browser's device key, and the hub
   answers what it now keeps. The routes in force are read first and sent again unless the owner changes them. The hub keeps the last
   owner word (a newer `signed_at_ms` wins; only an older or equal one is refused), so the window reads again on Save and, if the
   settings changed since the dialog read them, shows the ones in force and signs nothing (agora-ac's review): a client-side
   compare-and-set that leaves a sub-second race between that read and the write. The Usage panel's group label
   and the window's group commands wait: in slice 1 a group reaches a window only on a named account's `run` reading (note 10), and the
   hub's record of the group words a machine took (t-2870) has no read yet. They come with slice 2 (t-2155): an owner-only read of those
   words per machine, and the owner picks an account from the machine's `AgentAccounts`. Screens: `docs/ux/screens/project-quota-*.png`.
14. **The hub keeps route rows** (t-2870, 5f70d1f44, 2026-12-06). Note 11's "until the hub keeps route rows" ends here: on a link that
   agreed `usage.quota_routes.v1` the hub's view keeps the newest reading per (machine, route, attribution, kind, window), at most 64
   per machine, without its percent, and only in slice 1's shape (a `mixed` or `default_login` reading names no route, a `run` reading
   names a group). When a machine answers a `QuotaGroupSet` or `QuotaGroupClear` ok, the hub records the word as the machine keeps it, in
   its settings. What one project sees is judged at each read (`quota_view.rs`): nothing while `quota.share` is off; a machine whose key
   is off is `not_shared`, an offline one keeps its rows until they age; only routes in `quota.routes` (empty: the groups its running
   agents' accounts map to); note 6's freshness. White/agent-73's Q3 rule is applied failing closed, since a reading names no account: a
   group reading counts only while a recorded word on that machine and kind names its group, and only if it was observed at or after the
   newest word recorded there (the later of its signature and the hub's clock when it was recorded). Residuals: a word whose ok the hub
   never saw counts only once the owner sends it again; a node clock up to `QUOTA_SKEW_MS` ahead can place a reading from just before a
   word after it. The view, the advice and the notice are t-2155.
15. **Slice 2 as built** (t-2155, 2026-12-06). The view, the advice and the owner's group words are `CommandRequest` 196 to 198, answered
   by the hub itself under `usage.quota_view.v1` (d3e51887b, 84ce99510); agents ask through their node as the `BoardCall` tools
   `quota_status` and `task_route_advice` (dd0cb597c), which a node lists while its hub agreed that capability and its messages may cross
   nodes. Who may ask: the owner, or a person who holds the project on some machine (open question 3); the group words, the unscoped
   owner only. A window limited to projects sees every machine's plan routes (decision 11's one widening) but only the agents and leases
   its snapshot shows. As built, where decision 7 left it open: a group is combined per window (the newest reading across its members,
   the worse on a tie), then by its worst window; ranking puts the same checkout first, then grouped before coupling unknown, then the
   level, then the fresher reading (agora-ac's reading of decision 7 over decision 3); an agent's own `give` is `no_grant`, since a
   leader's grant is held by its node (ADR-0155) and the hub cannot vouch for it; a task named by its id alone is looked up on the
   shared board or the asking machine's own local board, never another machine's. Decision 8's notice (f80bbd603) is keyed per route
   and kind (stricter than per window), names the deciding window in its body, and is learnt, not told, at the first look after the hub
   starts. Residuals: the hub does not know whether a kind is installed on a machine it lists as `would start`; a group name no sharing
   machine maps yet is `never_observed` with an empty kind. The CLI is `agora quota show [--project]` and `agora task advice`; the
   window's panels and the acceptance demonstration with fake agents follow.
16. **The leader's move on a plan limit as built** (t-3205 S7 and S7b, 2026-12-06). Decision 10's `move_on_quota` is carried out on a
   node's own board by the mesh tool `task_transfer`, listed only to the grant's bound run while the grant holds `move_on_quota`, with
   the owner's transfer rules plus the leader's give rules (the machine's `team.leader_give`, the rates, a target acting without asking,
   the owner's signature again). The lead's call (agent-191): a node offers the capability `team.move_on_quota.v1` while its mesh
   writes teams on its own boards, and the window offers `move_on_quota` only where the board's writer offers it and
   `team.leader_give.v1`, both published in the machine's capabilities; `task.transfer.v1` cannot tell, a node of 0.3.57 offering it
   without the leader's transfer. On a node's own board the transfer record names the leader with an empty `for_owner`. The shared
   board's leader move waits for the hub's grants (S11).
17. **The shared board's checkpoint as built** (t-3205 S8a, 2026-12-06). The holder's `task_checkpoint` on a shared project goes to the
   hub as a `BoardCall` carrying the calling run in `from_run_id`; the node forwards it only while that run is the agent's run now.
   The hub takes it only from the task's holder and its running run, pins it to the row's claim revision (the hub sequence of the
   task's last `TaskChanged`), and keeps it as its own `TaskCheckpointChanged` event with a `CHECKPOINT` history line, so the board's
   record is not rewritten and any later write of the task drops it. A window limited to projects never sees it. The lead's call
   (agent-191): the hub offers `task.checkpoint.shared.v1`, and a node lists the tool on a shared project only once its hub agreed;
   the `from_run_id` schema comment follows in the next schema step the maintainer approves. The owner's hand-on of a shared task
   (the hub's `TaskTransfer`, with its probe to the target's node) is S8b.
   Since any `TaskChanged` drops the checkpoint, these are the hub's own writes on a claimed task, the ones no person and no
   holder makes (agora-ac's ask before S8b, read from `board/mod.rs`, `hub/stream.rs` and the mesh broker):
   - the holder's run ended or was replaced: at each board call `release_orphans` gives back a claim whose holder no longer runs in
     the view, unless its claim is kept (ADR-0124); `sync` unregisters an agent whose id another run took, which gives back its
     claims;
   - the hub's start or a node's restart: `reconcile_runs` gives back the claims of runs not kept, and the restart merge restates
     the rows it changed (`task_changes`);
   - a board join's promotion (ADR-0039 Amendment B) restates the joining node's tasks once;
   - a handoff or dispatch whose prompt could not be delivered puts the task back with its giver (`revert_handoff`, the delivery
     failure), a follow-on of a person's or the holder's act.
   A node's link going down without a restart writes none, and nothing fires while the holder runs on in the same run, so no
   checkpoint is dropped routinely and none goes to follow-ups.
18. **The shared board's transfer, the hub's transaction** (t-3205 S8b step 2a, 2026-12-06; agora-ac's design B). The hub answers the
   owner's `TaskTransfer` on the shared board itself, and every board decision is its own, in one transaction. Built first, not yet
   routed (a client's shared `TaskTransfer` still answers `protocol.capability_missing`):
   - The transfer's dispatch carries a reference only the hub mints for it (`dispatch_ref.rs`, a transfer reference): single-use, bound
     to the project, the task, the claim revision it replaces, the target node and agent, the target's first run and run, and the
     transfer id, and waiting two minutes at most. A client's dispatch never carries one: a client's `dispatch_ref` is replaced, and
     its own dispatches get plain references.
   - The target's claim under it replaces the holder's claim (ADR-0148's replacement path) only after the transfer's checks hold
     again under the hub's lock (`Hub::transfer_ready`, as a node's board reads them in S5): the receipts, the claim at the revision
     asked and held by another agent, the holder's checkpoint at that revision, no live lease of the holder in the project
     (`task.leases_held`, its paths), and the target running in the project under the first run and the run named, in the hub's view.
     The probe ran before, outside the lock, so the target's checkout can change between the probe and the claim: the claim proves
     the claim, not the checkout (T119).
   - The move, a `TRANSFERRED` history line (the owner, the holder as the actor agent, the target as the assignee; no `TAKEN_BACK` or
     `DISPATCHED` line) and the transfer's receipt are stored in one append, and the claim's answer carries the checkpoint, for the
     target's node to write into the prompt as untrusted data.
   - Receipts are settings rows, one per task (`task-transfer.<project>.<task>`, never under the `board.` prefix), holding at most 16
     transfer ids with the request each stood for and the claim revision it gave. A retried transfer replays its first result; an id
     seen with another request is `task.transfer_reused`. A failed check moves nothing and records nothing. The row goes when archive
     retention purges its task, after the purge is stored.
   Still to build: the owner's route (the checks, the probe to the target's node, the transfer's dispatch and its
   `TaskTransferResult`), the old holder's notice with its untyped prompts withdrawn, and the prompt's checkpoint block on the target's
   node. A node's restart restates the rows it changed (note 17), which drops a retained holder's checkpoint before any transfer.
19. **The owner's route on the shared board** (t-3205 S8b step 2b, 2026-12-06). The hub now answers the unscoped owner's
   `TaskTransfer` of the shared board (`local_board_node_id` empty; aimed at a machine it is `protocol.invalid_message` `field`
   `target_node`). It reads the request's fields and `Hub::transfer_ready` under the lock; a replay is answered at once. Otherwise the
   target's machine must have agreed on `task.transfer.v1`, `task.dispatch`, `task.dispatch_ref.v1` and `board.history.v1`
   (`protocol.capability_missing` naming the first it lacks), and the rest runs off the window's connection loop
   (`server/task_transfer.rs`):
   - a `TaskCheckpointProbe` to the target's machine, 5 s at most; its refusal passes through, and a look that is not `REACHABLE` is
     `task.checkpoint_unreachable` with `missing`;
   - then the transfer reference (note 18) and a replacing `TaskDispatch` to the target, its claim being the one board decision;
   - the receipt then says whether the task moved. The answer is `TaskTransferResult` with the target's claim revision and the
     checkpoint carrying the probe's check, or the node's own refusal, or `node.timeout`, after which a retry with the same id replays a
     move that went through. A timeout is answered as one even when the receipt shows the move: the target's prompt may still fail and
     give the task back, so only the node's answer that the dispatch was done makes it a `TaskTransferResult`. A probe answer that is
     neither a check nor a refusal is `internal`.
   The old holder's machine gets the board's fixed notice (`MeshPost` from the hub's `board`, the S5 words) from the move's commit:
   once for each move, whichever way the owner's answer goes. A
   target whose prompt could not be sent gives the task back (`task_dispatch_release`), and the transfer's receipt goes in that same
   commit, as on a node's board. The target's node writes the checkpoint into the prompt in its own untrusted block when a replacing
   claim's answer carries one (step 2c). It never says the target shares the holder's checkout, which only the target's node could tell.
   The hub lists `task.transfer.shared.v1` (hub only) in the `Welcome` of the unscoped owner's windows, beside `task.transfer.v1`,
   which cannot tell: a hub agrees on it from S5. A window offers the shared board's hand-on only where the hub lists it (t-3571), to
   agents on machines whose `NodeSnapshot.capabilities` hold `task.dispatch`, `task.transfer.target.v1`, `task.dispatch_ref.v1` and
   `board.history.v1`, which the hub now publishes. A node offers `task.transfer.target.v1` while its mesh reaches the hub, whatever
   boards it writes, and the hub's route takes only a machine that agreed on it (step 2e): `task.transfer.v1` cannot tell, as a node
   offers it only while it writes a board of its own, and one of 0.3.57 offers it without answering the probe. The same node offers
   `task.checkpoint.shared.v1` (S8a) while its mesh reaches the hub. The old holder's machine, on that notice, drops the holder's shared-board
   prompts for the task that have not reached it (a held prompt, or one queued behind a structured agent's turn), as a node's own
   board drops them at its move (step 2c-2). Only the exact notice does it: origin `hub` (which over the hub link only the hub
   names), from `board`, the task as its one ref and the S5 words for it. It only ever drops a prompt; nothing is given back, as the
   hub's board already moved the task.
20. **The leader's hand-on on the shared board, its schema** (t-3205 S11, decision D1 (a), accepted 2026-12-07, the maintainer, to
   agent-191: "1-5 evet", item 4). The hub carries a leader's `move_on_quota` on the shared board to the target's machine as a new
   `TeamLeaderTransfer` in `TaskDispatch.leader_transfer` (9) and `TaskCheckpointProbe.leader_transfer` (4), under the capability
   `team.move_on_quota.target.v1`, and the target checks the owner's grant and its own policy itself; no published field changes
   meaning. The text is [the S11 supplement](../reviews/2026-12-07-t3205-s11-schema-supplement.md) (accepted as sha256 28d34a05…;
   b3aaaa124 added three threat-model lines from agora-ac's read, no schema change). The record names the leader and the owner
   (`by` = `leader:<node>/<agent>`, `for_owner` = the grant signer's owner). Built after 0.3.59: S11a the target, S11b the hub, S11c
   the window's word, S12 the three-machine test.

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- Items written as "not yet", "follow" or "still to build" in decisions 9, 13, 15 and 18 are built since: the window's plan-limit panels (`apps/web/src/components/ProjectQuota.tsx`, `Quota.tsx`), `agora quota show` (`crates/agora/src/quotashow.rs`), the shared board's transfer route (`crates/agora-hub/src/server/task_transfer.rs`) and the leader's hand-on (`746b55ecf`, `e5ff62dbc`, `f499f93b7`); M8.11 is done (`c5c53e291`). Still open: attributing plan limits to the default login (card t-6787, a decision).
- **The default login's identity as built** (t-10725, after 0.3.86; this is note 10's "node-side default-login identity"). A kind's manifest
  may carry `[login_identity] file, key` (`docs/specs/agent-manifest.md`); the node (`crates/agora-node/src/login_identity.rs`) reads that
  value at most once a minute, off the supervision loop, and keeps only an HMAC-SHA-256 of it under a random key, in `<data>/quota-login`
  and `<data>/quota-login.key` (mode 0600), with when it was first seen. `quota_routes::DEFAULT_LOGIN` is gone: a kind with an identity
  ties its default-login readings to the owner's group as note 10 describes, a kind without one (Antigravity names no readable account)
  stays `mixed`. A changed identity makes its readings `mixed` until the owner signs the default login's route again (note 9); a group
  signed before the change, or a reading taken before it, does not apply. The hash is per node, so it cannot match one login across
  machines (t-10166's question is separate). The file is the tool's own and writable by the same user, so this is best effort against an
  accidental change, not against an adversary: an agent can only make readings `mixed` (a changed value), and can move them to another
  group only by keeping the old value written. `~/.codex/auth.json` also holds the login's tokens: the node reads the file whole into
  memory (a regular file of at most 4 MiB, opened without waiting), takes the one field and drops the rest at once; it keeps none of it.
  No schema change.

## Amendment A (Accepted 2026-12-17): the owner's Usage page folds machines of one account into one card (t-10166)

Status: **Accepted** 2026-12-17. The maintainer, relayed by agent-224 from his message of about 09:35: "Kota tekilleştirme: "ikiz
okumalar" evet, ADR-0156 ek evet, tek tıkla "bunlar tek hesap" evet, Claude e-posta karşılaştırması ileride." agent-224 then made the
intent exact (2026-12-17, about 10:50): "ikiz okumalar" is how rows fold **automatically**, because the pain is the same quota shown
four times; the one click is an **additional durable confirmation**, not a replacement. (An earlier draft of this amendment read the
approval as suggest-only; that read left the same four rows until a click and is withdrawn.) The design and the data behind it are
[the design note](../reviews/2026-12-17-quota-one-account.md); agent-246's attacker read of the first draft (auto-fold with a sticky
memory and chains of pairs) is why the rule below needs every pair to agree and keeps no memory.

### Context

The maintainer's own Claude, Codex and Antigravity logins sit on several machines, and Usage shows one card per machine: the same plan
windows up to four times. Decision 3 already folds machines into one card, but only through a signed quota group, and a machine
answers `QuotaGroupSet` only while its own policy `quota.share_to_projects` is on (default off). With the default policy an owner
cannot name a group at all (`agora quota show`: "No machine has taken a plan limit group from you yet"), so nothing folds.
Decision 3's rule "Agora never derives a group" protects routes and project views. This amendment leaves it whole for them and adds one
thing, for the owner's own display.

### Decision

1. **Twin readings are evidence, never an identity.** Two machines show *twin readings* for a tool when they share at least one
   *evidence window* and no shared window contradicts. A reading is an **evidence window** when it is fresh, was observed at most 6
   hours ago (a weekly window stays "fresh" for days by the window-length aging of `quota.ts`; that is too old to say two machines
   agree now), is not `reset`, has `used_percent` above 0, and its reset instant is anchored: `resets_at_ms - observed_at_ms` is not
   within 6 minutes of the window's full length (an idle window reports "now plus its length" and moves with every reading, so it
   neither confirms nor contradicts). For a window both machines report as evidence: reset instants more than 5 seconds apart
   **contradict**, whatever the sample times; otherwise the window **agrees** only when the two samples were taken within 2 minutes of
   each other and their percentages differ by at most 5 points (more is a contradiction); samples further apart prove nothing. Any
   contradiction in any shared window vetoes the pair, so a short window that agrees never outvotes a long one that does not. Nothing
   is read but the numbers of `AgentQuotaObserved`; no account field, email, hash or provider output is used, and ADR-0091's
   allow-list is unchanged. On the maintainer's real readings (48 hours, four machines) the same login's twin readings differed by 0 s
   (Antigravity) and at most 3 s (Codex) in reset, and at most 3 points in percent; the two different logins on hand (Claude Code on
   two machines) differed by days. A machine with no agent running for over 6 hours leaves the card; the owner's confirmation (3)
   keeps it.
2. **Automatic fold, in the owner's display.** Machines whose readings are twins fold into one card whenever the evidence holds now:
   every pair of the set must show twin readings (never a chain of pairs), all readings fresh, and doubt never merges. There is no
   sticky memory: when a pair loses fresh agreeing evidence (a reading stale, missing, idle, or contradicting) the card separates into
   its machines' own cards, and a machine that stops matching says so in a short note (the window remembers which machines shared a card for the visit only; a fresh visit has nothing to say, so the memory is never stored or synced). A folded card shows the freshest reading per window, says "also on" with the machines'
   names and in one line why ("same reset times"), and each machine's own row, source and age are one expansion away.
3. **The owner's two clicks are durable statements.** "These are one account" keeps its machines folded whatever the readings say (the
   card notes it when a pair's readings differ); "Not the same account" means those machines are never folded together by their
   readings. Both are kept as one per-user synced setting `usage_accounts` (the tool, the machine ids, the time), an opaque
   `UserSettings` value (ADR-0113 decision 6; the hub's list of known keys gains the key, no message, field or capability changes;
   at most 200 words of at most 32 machines). Devices can write overlapping words, so the rule is evaluated at read time: for a pair
   of machines the latest word that names both wins and "not the same account" wins a tie; a narrower word leaves the pairs it does not
   name as they were; owner words are taken latest first, then by key, never in arrival order. A machine joins a confirmed card by its
   readings only when it is a twin of every machine on it and not told apart from any; the card says which machines the owner
   confirmed and which joined by readings, and the joiners leave when their evidence ends.
4. **Display only.** The fold is computed in the owner's own windows (Usage page, side panel, phone). It has no effect on quota groups
   (a machine in a signed group is never folded again), routes, route advice, agent chips, the start hint, `quota_changed` notices,
   project views or any other person, and nothing is sent to a machine or kept by the hub beyond the opaque setting. Decision 3 stands
   for all of those: a group is the owner's signed statement. The terminal client keeps its per-machine rows until a later step.
5. **Not in this amendment.** Writing the signed group of decision 3 from the same click: only for machines whose policy accepts group
   words, and only as a separate, later step. A login identity hashed on the machine (ADR-0165, deferred) and the comparison of Claude
   Code logins by email through ADR-0149's signed request ("ileride", later) need their own decisions.

### Threat model

The readings come from nodes: a node under a member's control can misreport or withhold its own readings, and could make two of an
owner's machines fold or stay apart. Plan limits already reach only the owner's unscoped windows (privacy rule of ADR-0091 step 3);
the fold needs every pair to agree, ends on any disagreement, keeps no memory, and changes nothing but the owner's own display, so the
worst case is one card the owner sees as two or two as one, each machine's reading one expansion away and the owner's two clicks as the
remedy. A coincidence of two different logins (reset instants within 5 seconds, percentages within 5 points, readings within 2
minutes) is possible and is not bounded by this text; the card names its machines and says why it folded, and "Not the same account"
ends it for that pair.

### Build, in small steps

A pure rule (`foldsOf`, `pairWord`) and the fold in `apps/web/src/net/quotaTwins.ts` and `quotaPlans.ts`; the `usage_accounts` codec and sync; the
card's "also on" line, machine expansion, split note and the two clicks in the Usage page, side panel and phone (en and tr, formal
Turkish); the hub's known-key line and test; golden cases shared with the terminal client if it adopts the rule later. Red tests
first: four machines of one login fold by themselves; two logins never fold; unknown, idle, stale and one-sided readings never fold; a
chain of pairs does not fold; "one account" folds and notes a difference; "not the same account" stops a pair; a signed group wins;
nothing leaves the window.
