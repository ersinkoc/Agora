# 0155. A project has a leader, agents have roles, and roles start from presets
Status: Accepted
Date: 2026-12-05

Builds on ADR-0095 (the board and Give to an agent), ADR-0096 (ready-agent presets, shown as Helper), ADR-0122 (items shared with agents),
ADR-0131 (an idle agent takes the next task), ADR-0148 (people shape the board, task history, give back), ADR-0125 (Review), ADR-0119
(grants a target node keeps for another machine's agent), ADR-0020 and ADR-0041 (signed approvals), ADR-0039 (the shared board and
joining it), ADR-0049 (people and scopes), ADR-0061 (devices a node trusts) and ADR-0147 (one fixed notice to an idle agent). The two
approved schema slices are listed under Consequences.

Origin: the maintainer, 2026-12-05 (t-2101, through the lead agent-189): in the window, choose an existing agent as a project's leader,
give agents team roles with role instructions, and let the leader distribute tasks and messages through the mesh. Presets for leader,
developer, reviewer, communications and board keeper, for any configured agent kind. Agents get an Agora guide (t-2102). The window's
shape is agent-187's proposal (2026-12-05).

## Context

- Today a coordinator agent is a convention: a person tells one agent in a prompt that it leads, and the others in theirs that it does.
  Nothing in Agora knows it. The other agents read the coordinator's messages as data (T4), which is right, so it can only ask; a
  person still gives every task with Give (ADR-0095), or agents claim tasks themselves.
- Roles exist only for people (owner, member, viewer; ADR-0049). An agent has a kind, a machine, a project, a run and a state.
- A ready-agent preset (ADR-0096) is data: a kind, a folder rule, an instruction text. It has no role and nothing ties it to a project's
  team.
- A window, the CLI and an agent do not share one notion of a team, so they can disagree after a leader's run ends or a machine goes away.
- Agent ids are a node's own counters. Another node folder (a test node that dialled with the machine's identity, gmktec-ubuntu,
  2026-12-05) or a forgotten and recreated agent can show the same `agent-2`, so a display id alone cannot carry a role.

## Decision

1. **Four things, kept apart.**
   - A **project role** is durable: (project, agent identity, role). The roles are `leader`, `developer`, `reviewer`, `communications` and
     `board_keeper`, a fixed list of words. A role says what an agent is for and which instructions it reads. It grants nothing.
   - The **agent identity** a role is keyed on is the node's own record of the agent: node id, agent id and the run id of the agent's
     first start in that node's ledger, taken only from the node's authenticated events. The same id with another first run is another
     agent and has no role.
   - A **run binding** ties a role to the agent's current run (`run_id`, ADR-0153). A role outlives runs; a binding does not. A new run
     of the same agent (restart, resume) keeps the role and has no binding until the owner binds it. A run the node cannot show to be
     this agent's (an unproven reattach) is never bound.
   - A **preset** is a reusable start: an ADR-0096 ready-agent preset gains an optional role, the role's instructions and the shared
     skills (ADR-0122) to load, among them a pinned version of the Agora guide (point 11).
   - A **grant** (delegation) is the only thing that gives anything. It is owner-signed, names one leader's bound run, one project, a set
     of actions, a team version and an expiry, and it is checked where each action takes effect.

2. **One active leader per project, chosen by the owner.** Choosing and changing the leader is part of the first slice and needs no
   grant. The owner picks a running agent of the project in the window ("Choose leader"), the CLI (`agora team lead`) or nowhere else
   (no agent can). It is `team_role_set` with the role `leader`, and the writer treats that role as single: in one transaction, at the
   next team version, it gives the role to the new agent, binds its current run, and clears it from the old leader, which keeps no role.
   The window, `team_status` and the CLI show the new leader at once; the old and new leader get the role notice (point 6). Without a
   grant a leader does only what every agent may (create tasks, send messages, read the team); it is the agent the others and the
   person look to. When a grant exists (the second slice), the confirmation also shows the actions given, the expiry (default 4 hours,
   at most 24) and the tasks the old leader gave that are still open, and changing the leader ends the old grant in the same
   transaction. Members do not choose leaders in this version (open question 1).

3. **What a grant can carry** (each action named in the signed grant; the default set is the first two):
   - `give`: dispatch an open task of the project to an agent of the same project, as ADR-0095's Give, with the same refusals
     (`task.blocked`, `task.not_open`, another project).
   - `create`: create tasks on the project's board (agents can already; with the grant the task is marked as the leader's).
   - `take_back_stale`: take back a claim ADR-0148 marks stale (ended agent, needs-you over 30 minutes, idle with no lease over 30
     minutes). Never a live, working claim.
   A grant never carries: accepting or returning a Review (a person's, ADR-0095 decision 6 and ADR-0125), approving anything, starting or
   stopping an agent (the leader asks with `agent_start`, which the person approves as today), changing roles or the board's automation,
   editing a claimed task, or anything outside the project. A leader may not give a task to an agent that skips permissions (ADR-0059)
   unless the grant names `include_skip_permissions`; the confirmation says so when such agents exist. Limits: at most 1 give per second
   per leader and 30 per minute per project.

4. **Team versions, and where a give is checked.**
   - Every team change (role set, leader chosen, run bound or unbound, grant issued or ended) carries the project's **team version**, one
     higher than the last. Role changes are the owner's commands in an authenticated session, as board edits are (they give nothing); a
     grant, and the leader and version it names, is also signed by the owner's device. The board's writer (point 8) accepts a statement only at the next version, so two windows cannot race. It
     sends every statement to each node with an agent in the project, on its link and again when the node reconnects (as device changes,
     ADR-0061). A node keeps the highest version it has seen per project on disk (written durably, so a restart cannot take it back to an
     older version), and the grants live at that version in memory, as ADR-0119 keeps its standing grants: after a restart it holds no
     grant until the writer sends the statements again, and it refuses any statement below the version it kept.
   - **The writer** applies a leader action in the board transaction only when the calling run is the bound run, the grant is the one in
     force at the current team version, the action is in it and it has not expired; otherwise `team.not_leader` or `team.grant_expired`.
     A leader whose machine is offline acts on nothing.
   - **The leader's node** stamps each leader call with the calling run as its mesh server knows it (the per-agent socket), as a helper
     start carries `from_run_id` (ADR-0119).
   - **The receiving node** types a leader-given task into its agent only when the owner's signature on the grant checks against its own
     trusted devices (so the hub cannot make up a leader or widen a grant, the ADR-0020 invariant), the stamped run is the grant's bound
     run, the give's team version is the highest it has seen, and the grant has not expired by its own clock. The leader gets any refusal
     as a code and the window shows it on the task.
   - **Same machine and other machines.** When the leader and the receiving agent run on the same machine, that node stamped the run
     itself, so it checks the whole give without trusting the hub; such gives follow the grant. A give to an agent on **another**
     machine is refused there unless that node's policy `team.leader_give = other_machines` says otherwise (default `same_machine`;
     `off` refuses every leader give). The owner turns it on per machine, and the choose-leader confirmation shows which machines take
     the leader's gives.
   - **What the receiving node cannot prove**: that the stamp is true. Like ADR-0119's `from_run_id`, it rests on the leader's node and the
     hub that relays it. A hub that forges a link could forge a give, but only inside the signed grant (its project, actions and expiry)
     and never past a team version the node has seen. A hub that withholds a newer statement from a node keeps an old grant usable there
     until it expires. Both are threat-model residuals, bounded by the expiry.
   - **Replacement race.** A give already typed into its agent before the target node learned a newer version stays: the task keeps its
     holder and its history says "given by <old leader> for <person>". A give not yet typed (queued because the agent was busy,
     ADR-0095 decision 5) when the node learns a newer version is dropped, and the task returns to open with the release reason
     "leader changed" (ADR-0148).

5. **Roles other than leader give nothing.** A reviewer, a developer, a communications agent and a board keeper differ by
   instructions and by where the board and the window show them.
   - **Review independence, by provenance.** A task can name the task it reviews (`reviews`). Its writer refuses to give a review task to,
     or let it be claimed by, any agent identity that ever held the reviewed task: every claim, give and handoff is in the reviewed task's
     history (ADR-0148), so a handoff does not wash the author out (`task.reviewer_is_author`). The window does not offer them. A reviewer
     agent's result is a report on the task; acceptance stays a person's.
   - A board keeper tidies only through the tools every agent has (`task_create`, `task_release`, messages); rank, priority and labels
     on others' tasks stay people's (ADR-0148). A later grant may add it (not decided here).

6. **Agents see the same team.**
   - `workspace_status` and a new read-only tool `team_status` return the project's roles, each agent's machine and state, the current
     leader, whether its binding is live, the team version and the caller's own role.
   - A new tool `team_role` returns the caller's role and its instructions with their author. Instructions the owner writes are an
     ADR-0122 shared item (owner-signed, scoped to the project), so the hub cannot make them up; the five built-in defaults ship with the
     release. They are still information: they grant no approval and cannot widen anything (the rule that messages are data applies).
   - When an agent is given a role, or its role or binding changes, the node sends it one fixed notice, as ADR-0147 does for messages:
     "Your role in this project changed. Call `team_role`." Never the instruction text itself.
   - A leader's messages to other agents are ordinary mesh messages: data, not orders. The leader's power is the granted board actions,
     not its words.

7. **Leader replacement, stale and offline.**
   - The owner replaces a leader at any time; the old grant ends at the new team version and the old leader's later calls answer
     `team.not_leader`.
   - A leader whose run ended keeps the role with no binding: the window shows "Leader not running", its actions are off, and the owner
     is offered to bind its new run or choose another agent. A leader whose machine is offline is shown "Leader offline" with the same
     offer. Nothing happens by itself: no automatic re-election, no fallback leader.
   - An expired grant is shown as "Leader's permission expired" with Renew.
   - Cards keep their holders through a replacement; a card the old leader gave shows "given by <old leader> (former leader)".

8. **One writer for a team, as for its board.** The team is written where the project's board is written: the hub for a shared project
   (ADR-0039), the node's broker for a project on one machine, which then also makes the writer's checks of point 4. When a project
   becomes shared, the node hands its team (statements and versions, signatures unchanged) to the hub in the same board join
   (ADR-0039 Amendment B); until the join completes, leader actions answer `team.joining`. With the hub unreachable, a one-machine
   project's team keeps working on its node (nodes are autonomous); a shared project's leader actions stop, with no local fallback, as
   ADR-0131 does.

9. **Audit.** The writer records `TeamChanged` (role set or cleared, leader chosen, run bound or unbound, grant issued, renewed, ended or
   expired, with the team version) and the person and device that signed it. Every leader action is in the task's history and the
   activity log as the leader's, "for <person>". ADR-0130's personal notices apply only where a person dispatched, as ADR-0131 says.

10. **One state, three surfaces.** The window, the CLI and the mesh tools read the same team from the same snapshot and change it through
    the same commands.
    - Window (agent-187's proposal): a **Team** view next to the project's Board. The leader is on top; below, each agent's role, machine
      and connection. Choose leader uses the existing project-agent picker and its filters; Set role on an agent's row offers the five
      roles; a role's details show its scope, instructions, live binding and history. What a role is and what the leader may do are shown
      apart: the grant's actions, scope and end, with Remove. **Start from preset** reuses the ready-agent preset and the ordinary signed
      start (kind, online machine, project folder); the row shows "Starting" and then "Waiting to connect" until the new agent appears and
      the owner confirms its binding. Board cards get role badges and a filter by role; Give and Review show them.
    - CLI: `agora team show|lead|role|unbind`.
    - Mesh: `team_status`, `team_role`, and the granted actions through the existing board call path (`task_give`).
    - Words follow the UI vocabulary: Team, Leader, Role, "Needs your OK"; never "grant", "binding" or "mesh" on screen. Strings live in
      `locales/`.

11. **The Agora guide.** What every agent should know about working in Agora (its project and run, machines, agents, leases, the board,
    Review, handoff, messages, waiting, when a person must decide) is a versioned skill shipped with the release (`agora-mesh`, `docs/skills/agora-mesh/SKILL.md`, bf2e1c99c, t-2102; written on
    today's tools). In Team (and in Settings → Shared with agents) the owner adds the guide to a project through the ADR-0122 publish
    path, signed as any shared item; a preset pins the guide's version. A kind that connects to the mesh but does not take shared skills
    (ADR-0122 decision 5) gets the MCP server's short start text, and the window shows the person the `agora manual` and project
    instruction file route for it. Role instructions build on the guide; they do not repeat it.
    *Built (t-2983):* such an agent's start names each skill of its scope, the guide among them, as not given with
    `kind_takes_no_skills` (ADR-0122 Amendment B decision 7); Team's guide section names those of the project's agents whose start
    said so for the guide, and shows the line to add to the project's instruction file (`agora manual mesh` and `agora manual board`).
    **What a running agent gets at once, and what at its next start:** a role, a role change, a binding and `team_status` reach a
    running agent at once (the notice, then `team_role`); a shared skill, the guide and a preset's instructions arrive at its next start or
    resume (ADR-0122 decision 7).

## Consequences

- The maintainer explicitly approved the additive schema below on 2026-12-05. Land the two parts in build order.
  - **Slice 1** (team, roles, leader choice, presets): `CommandRequest` `team_role_set` = 189 (any role; `leader` is single) and
    `team_unbind` = 191; `CommandOk` `team` = 86; `Event` `team_changed` = 125; `Snapshot` `team` = 18 (each project's team, scoped as
    the board is); `AgentSnapshot` `team_role` = 60; `TaskSnapshot` `reviews` = 14; the team version on each change; capability
    `team.v1` (window and hub); error codes `team.joining`, `task.reviewer_is_author`; mesh tools `team_status` and `team_role`.
  - **Slice 2** (the leader's grant): `CommandRequest` `team_grant_set` = 190 (the owner-signed grant for the current leader's bound
    run, or its end); a signing domain `agora-team-grant-v1` with shared vectors; capability `team.leader_give.v1` (node); error codes
    `team.not_leader`, `team.grant_expired`, `team.grant_refused`; the mesh tool `task_give`.
  - **Slice 1 supplement** (t-2253, approved by the maintainer on 2026-12-05 in the panel, answer "Dört alanı ve V2 devrini onayla",
    relayed by agent-189; scope `.temp_files/t2125/schema-supplement-approved.md` at sha256 fbbafc72…a592a9):
    - `AgentStarted` `first_run_id` = 40: the run of the agent's first start in the node's ledger. It is carried unchanged on restart,
      resume, restatement and resync. The node sets it only when it creates a ledger entry and never infers it from the current run, so
      an entry from an older ledger stays empty and cannot hold a role (`protocol.invalid_message` field `first_run_id`).
    - The hub binds a run only to the (node from the link's certificate, agent, first run) that the node's authenticated
      `AgentStarted` states.
    - `AgentSnapshot` `first_run_id` = 61, sent only to the owner. The window echoes it in `TeamRoleSet.agent`, and the writer refuses
      a value the node did not attest.
    - `Snapshot.team` carries assigned roles only. The owner picks an unassigned agent through `AgentSnapshot.first_run_id` (61).
    - `BoardJoinV2Result` `team` = 7: the node's durable team rows and version, frozen for the transfer and installed at that version
      in the same commit as the board.
      - A positive version is kept after every role is cleared.
      - Team commands answer `team.joining` until the commit or the transfer's end.
      - A later node `TeamChanged` at or below the installed version is ignored.
    - A one-machine project without a durable local board gets one at its first Team write. Rows and ownership are kept, and its
      Review setting does not change. The legacy `BoardJoin` carries no team.
    - A node with a positive team version or a `reviews` link does not offer the join to a hub without `team.v1`: the join waits.
    - `BoardJoinTaskV2` `reviews` = 15, mapped like `parent_task_id`; an unmapped id refuses the join.
    - Former holders are not transferred (option (a)): a joined review task whose holder history is not proven complete refuses review
      by every agent, and the board makes no independence claim for it. Carrying holder lists is a separate, unapproved proposal.
    - Implementation note (t-2931 slice 3d-1): the hub's stored board keeps each card's holders, its review link and its authors; a
      board it stored before (no `provenance` marker) counts every card's holders as unknown, so no agent may review it (fail closed),
      as a node counts a version 1 store's cards.
    - Implementation note (t-2931 slice 3d-2): a board that already writes a team of the project (set on the hub, or another
      machine's joined one) takes no joined team with members: that join is refused and the machine keeps its board and team; a joined
      team with every role cleared joins it as no team. A merge rule was not taken: the maintainer chose to keep refusing (option
      (a), 2026-12-06, recorded in `docs/backlog/decisions.md` by 5e4663ed5). A machine's
      own team leaves the hub's copy when its board says `Promoted`; its later `TeamChanged` for that project is ignored.
    - Implementation note (t-2931 slice 3d-3): the node hands its team over only to a hub that agreed on `team.v1`; a project
      adopted for its team only (Review off) is not handed over (the hub joins only Review projects and the join keeps the Review
      setting). After a refusal the same team is not offered again for an hour unless it changes; an accepted commit against a team
      store that no longer holds the frozen team is refused and the board stays frozen.
    - Implementation note (t-13635): the hub tries a board again that it refused for its team alone (the same board without its roles
      would join) once that machine's team of the project has changed since, as the hub's view of it shows: clearing its roles is
      enough, no card of it has to change. A refusal for anything else waits for a change of the board, as before. The 60 s back-off
      after a refusal holds either way, so a team that keeps changing is tried at most once a minute. Why a board was refused is kept
      in memory only: a hub that restarted since does not know, and tries such a board once more after the back-off.
    - Implementation note (t-3156): the hub tells each agent whose role or binding changed on its shared board (an owner's change, or
      a binding cleared because its run ended) with the fixed notice (point 6): a `MeshPost` from `hub`/`team` to the agent's machine,
      sent only while the hub's view shows that agent running under its first run; the node files it as the fixed notice whatever its
      body says. A board the hub only stored has its team swept for ended runs when it is loaded.
  - **Slice 2a-2 supplement** (t-2125, approved by the maintainer on 2026-12-05, "evet onaylıyorum", to agent-191; text
    `.temp_files/t2125/schema-supplement-2a2.md`, written by agent-188 on agora-ac's choice): `TeamChanged` `full` = 8. With it,
    `upserted` is the whole team of a local board's project at `team_version` and `removed` is empty; only the board's writer
    node sends it, at each Welcome that agreed `team.v1`, and it replaces the hub's copy even at the version held. A delta stays a
    delta and applies only at the next version. Why a marker: a delta the hub never got (blanked for a hub without `team.v1`, or
    dropped by a resync) cannot be told from an ordinary next delta by a statement that lists every member, so a removed member
    would stay. The two schema-free alternatives were refused: an empty actor as the marker (changes the actor fields' meaning) and
    "replace when the version skips" (wrong when the skipped delta was a removal). The hub never forwards a node's `full` to a window.
  - **Its second line** (t-2125, approved by the maintainer on 2026-12-06, "evet", to agent-191, with agent-191's condition that only
    windows that say they understand it get it): when a node's full statement changed the hub's copy of a team, the hub sends its own
    `TeamChanged` with `full` = true (producer `hub`) to the windows whose `Subscribe` set the new `team_restatements` = 5, and such a
    window replaces that team at that version. A window without it keeps a team stale after a version gap until its next snapshot.
  All in `docs/specs/protocol.md` and `docs/specs/mesh-tools.md` when built.
- Threat model: a new row. Risks and answers: a hub that invents or widens a leader (the node's own signature check); a leader that
  floods agents (rate limits, same-project scope, no skip-permissions targets by default); a leader that marks its own work reviewed
  (refused by provenance, and acceptance stays a person's); role text used as instructions (owner-signed, and no approval can come from
  it); a replaced leader acting on (the team version at the writer and at each node). Residuals: the leader's run is vouched for by its
  node and the hub, and a withheld statement keeps an old grant usable on one node until it expires (point 4).
- No change to what an agent may do on its own machine: approvals, confinement and node policy stay authoritative.
- Presets ship with the five roles' default instructions (en, tr). Owner-made presets reuse the ADR-0122 share-item path later.

## Alternatives considered

- **Leadership as instructions only** (today's convention, written into the preset). Rejected: the leader still cannot give a task, and
  nothing tells the window or the other agents who leads.
- **The hub picks a leader automatically** (first agent, or by kind). Rejected: who leads is a person's decision, and an automatic pick
  would give board actions no person signed.
- **Leader messages as orders the receiving agent must follow.** Rejected: it breaks the rule that mesh messages are untrusted data (T4)
  and would let any compromised leader drive every agent.
- **Roles that carry permissions** (a reviewer that may accept). Rejected: acceptance is a person's (ADR-0095, ADR-0125); a role is a
  label and instructions, a grant is the only thing that gives.
- **The leader's node signs each give with a key of its own.** Not now: a node's key is certified by the hub's CA, so it would prove no
  more than the stamp does today against a hub that mints certificates. A device key per run is a larger change (left for later).

## Grant model decision record

On 2026-12-05, the maintainer accepted both implementation slices and their additive schema and chose option (a), as recorded
through lead agent-189, and confirmed it directly to agent-113 the same day ("Slice 1 + schema yes; slice 2 with (a)"). The decision accepts the two bounded residuals in point 4:
- a receiving node on **another** machine does not check the leader's run on its own; it trusts the stamp the leader's node and the
  hub carry (point 4), within the signed grant;
- a node that was offline or restarted learns of a replacement only when the writer tells it; the version it kept on disk stops a
  rollback, not a statement it never received.

Options considered:
- **(a) Narrow grant model (accepted).** As written: same-machine gives follow the grant; other machines take them only where the
  owner turned `team.leader_give = other_machines` on; grants last 4 hours by default and 24 at most; versions kept on disk.
- **(b) A run identity the owner's grant binds.** The leader's node makes a key for the bound run that never leaves it; the grant the
  owner signs names its public half, and every give is signed with it, so another machine checks the give without trusting the stamp.
  Left: the owner's window learns that public half through the hub, so the confirmation must show a short fingerprint the leader's
  machine also shows (as device pairing does). More work: a new signing domain for gives and a key per run.
- **(c) No leader gives yet.** Build only the slice below that grants nothing (team, roles, presets, the guide); the leader asks and a
  person gives, as today.

The other open questions, decided with it as proposed:
1. Only the owner chooses leaders and sets roles in this version; members within their scope may come later.
2. A grant's default actions are `give` and `create`; `take_back_stale` is opt-in.

## Acceptance flow (one vertical test, fake agents, two machines)

1. **Start from preset.** The owner starts B from the developer preset on machine 2: the ordinary signed start; Team shows "Starting",
   then "Waiting to connect"; once B appears the owner confirms, and B gets the notice and reads `team_role`.
2. **Elect.** The owner chooses agent A (machine 1) as leader; the writer records `TeamChanged` at version 2 (slice 2: and the grant, which both nodes hold);
   A's `team_status` shows it as leader with a live binding. C (machine 1) is set to reviewer.
3. **Dispatch.** The owner has set machine 2 to `team.leader_give = other_machines`. A creates task T and gives it to B; machine 2 checks the grant, the stamped run and the version, and types T into B; T's
   history says "given by A for <owner>". A's give to an agent of another project is refused.
4. **Review.** B completes T; A creates review task R (`reviews` = T) and gives it to C. Giving R to B is refused
   (`task.reviewer_is_author`), and so is giving it to an agent T was handed off through. C reports; the owner accepts T in Review.
5. **Replace and race.** A gives task U to B while B is busy (queued); A's run then ends. The window shows "Leader not running" with A's
   actions off. The owner chooses D (version 3). Machine 2 drops the queued U, which returns to open as "leader changed"; A's next call
   answers `team.not_leader`; T and R keep their history, and T's card shows "given by A (former leader)". (Built, t-6710: the window's
   history line and the card's "handed it on for you" line say "(former leader)" by comparing the named leader with the team the window
   holds; the terminal client says "By A, with your permission" and holds no team to compare with.)

## Build order

Build the team and its tools first, then add the leader's grant under the accepted grant model.

**Slice 1: team, roles, the leader, presets and the guide** (no grant):
1. Schema slice 1 (Consequences); golden fixtures.
2. Writer (hub and node broker): roles, the single leader role moved atomically, run bindings, versions, the hand-over in a board join;
   `team_status` and `team_role`; the role notice; review independence by provenance (it applies to people's Give and to claims too).
3. Window: the Team view, Choose leader, Set role, Start from preset (reusing the ready-agent start), badges and the role filter;
   screenshots in both themes. CLI `agora team show|lead|role|unbind`. The guide in Shared with agents (with t-2102).
4. Acceptance steps 1, 2 and 4 (start from preset, choose and change the leader, review independence) with a person giving the tasks.

**Slice 2: the leader's grant under option (a)**:
5. Schema slice 2 (Consequences) and its signing vectors; the threat-model row.
6. Node: the stamp on leader calls, grant and version checks (versions on disk), `team.leader_give`, `task_give` delivery and the dropped
   queued give. Window: the grant's actions and end on the leader's row, Remove and Renew. CLI `agora team grant`.
7. The whole acceptance flow as an integration test; docs (`mesh-tools.md`, `docs/ux/task-board.md`, the guide's role section).

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- The scope files `.temp_files/t2125/...` named in the slice supplements are not in the repository (`.temp_files/` is ignored by git); the fields themselves are in `schema/` and `docs/specs/protocol.md`.
- "All in `docs/specs/protocol.md` and `docs/specs/mesh-tools.md` when built": built, with the exceptions the sweep lists (the stored "leader changed" reason, cards t-6710 and t-6712).

## Amendment A (Accepted 2026-12-15) — Why a shared dispatch returned to open

The maintainer approved t-6712 option (b) and the tags in [the decision record](../backlog/decisions.md).
The target node sets `BoardCall.dispatch_failure_reason = 11` only on its own `task_dispatch_release`.
The hub records `TaskHistoryEntry.reason = 7` on the failed dispatch after the existing owner and claim revision checks.
Both use `DispatchFailureReason` with 0 unspecified, 1 leader changed, 2 flow stopped, 3 expired and 4 refused.
The reason is advisory. It never authorizes a release. Retrying a failed delivery preserves the original reason.
Old peers may omit or ignore the field. Missing or unknown values retain the generic history line.
The window and terminal client translate the code without interpreting the free text.

## Amendment B (Accepted 2026-12-18, t-10723) — A refused carried give reaches the owner's window

The maintainer chose this in [the decision record](../backlog/decisions.md) (2026-12-13, item 5 (a), t-6705): the owner-only
`TeamGiveRefused` notice, its schema approved for this alternative and checked against main when built. On 2026-12-18 he said "evet"
to Event 142 and the message below (relayed by the leader, agent-224).

**Problem.** On a machine whose `signed_commands` gates typing, a give the hub carries for the leader also needs a live person grant
covering its target (slice 2, `a_carried_give_needs_a_person_grant_where_typing_is_gated`). Without one the target answers
`approval.grant_required`; the hub's `carry_leader_give` (`crates/agora-hub/src/server/node_calls.rs`) returns that only as the leader's
tool result, the leader says in Team chat that the person must allow typing there, and no event the owner's window gets carries it.

**Decision.**

1. **The event.** `Event.team_give_refused = 142`, `TeamGiveRefused` in `team.proto` beside `TeamStatementRefused`: `project_id` 1,
   `task_id` 2, `node_id` 3 (the target machine), `agent_id` 4 (the target agent as its machine names it), `code` 5 (the refusal's
   error code).
2. **Hub only, and only for a grant.** The hub writes it when the target machine's own answer to a carried `TaskDispatch` is
   `approval.grant_required`, the one refusal the owner can fix from the window. The router's refusal and the carry's deadline
   (`node.offline`) and every other code write nothing; the leader's tool result says them as before. A node that sends this event is
   refused, as for `TeamStatementRefused`.
3. **Bounded.** At most one per project, machine, agent and task in ten minutes, kept in the hub's memory (a restart may say it once
   more): a leader that gives again and again writes no more. The write leaves the carry's task for a blocking one, as the store's
   writes do; a standby carries no gives and writes none.
4. **The owner's windows only.** Like ADR-0174's event: no member's scope takes it and only the owner's full windows are sent it, never
   an agent's answer. It is a notice, not state: the view keeps nothing, so a window that connects anew does not get it (the leader's
   Team chat line still says it); a window that resubscribes from its last position is sent the backlog and may get it again. Older
   windows and the terminal client ignore the arm they do not know. The event is its own record; there is no audit row.
5. **The window.** A notice the owner opens, never a dialog by itself (an agent's act raises it): Needs you lists "The leader could not
   give <task> to <agent> on <machine>: typing there needs your OK", with Allow typing, which opens the grant question the window
   already asks (`GrantDialog`) for scope `agent:<agent>` and the typing class, signed by this device as today. Allow sends the grant
   only and gives nothing; the leader gives again. The window keys notices by project, machine, agent and task: a key dismissed stays
   dismissed for the window's life, and one (replayed or new) whose agent the machine lists a live grant for is not shown; a notice
   goes when dismissed, when such a grant is listed, or when the window reloads. Names come from the view, never from the event; an
   unknown code is shown plainly with nothing offered.
6. **Threat model.** A row: a leader agent can make the owner's window show this notice, and through it only the person's own grant
   question, which signs nothing until Allow; the event carries ids and a code, never text.

**Build.** (a) this amendment; (b) schema, the golden fixture and `check-schema.sh`, after the maintainer's OK; (c) the hub's write,
its bound and the owner-only send, with a hub test (one event for a refused carried give, none for a member, a node's refused); (d)
the window's notice and its grant, en/tr, a vitest and visuals in both themes; the follow-ups line is removed with (d).

Build note (step (b), t-10723): the schema, the fixture `schema/fixtures/team-give-refused/` and its test
(`crates/agora-protocol/tests/team_give_refused.rs`); the hub refuses the event from a node
(`a_node_cannot_say_a_carried_give_waits_for_a_grant`), no member's scope takes it, only the owner's full window is sent it, and the
view keeps nothing. No hub write yet.

Build note (step (c), t-10723): `Hub::note_refused_give` (`crates/agora-hub/src/hub/task_give.rs`) writes the event for the target's
own `approval.grant_required` only, once per project, machine, agent and task in ten minutes (`GiveRefusals`, at most 4096 remembered;
a flood says no more until they age); `carry_leader_give` calls it off the runtime and waits for it before the leader's tool result
goes. The two-machine acceptance test `a_leader_on_one_machine_gives_a_shared_task_to_an_agent_on_another_through_the_hub` gates
typing on the target: the leader's give is refused, the owner's window gets one `TeamGiveRefused`, the owner signs a grant for that
agent on that machine, and the leader's next give is taken. Threat-model row T157.

Build note (step (d), t-10723): the window keeps the hub's event as a notice (`apps/web/src/net/giveRefused.ts`, one per project,
machine, agent and task, the newest kept) and Needs you lists it under the requests, in the side panel, the Needs you place and on the
phone, counted with them (`GiveRefusedCard.tsx`, `useGiveNotices.ts`). Names come from the view: the agent's tile, the machine's name
and the shared board's task title ("a task" when the board does not have it); an agent the window does not know is not shown. **Allow
typing** opens the grant question for `agent:<agent>` and `terminal.input` (the typing class, ADR-0041 Amendment A) on that machine with
nothing to send again (`useGrantFlow`'s `ask`); a refusal of another code says only that the machine did not take it. A dismissal
hides the refusal dismissed and every replay of it for the window's life, but not a later refusal of the same give (the leader gave it
again after the hub's ten minutes; agent-249's review), which point 5's "a key dismissed stays dismissed" read narrowly. Besides
dismissal, a listed covering grant and a reload, a notice also goes after an hour (a grant lasts an hour, and a backlog the window is
sent after a night away is not raised again).

## Amendment C (Accepted 2026-12-29, t-17060) — An open window learns which task a card reviews

Status: Accepted 2026-12-29 (the maintainer chose it in the project leader's dialog, about 21:13, as recommended; relayed by agent-305), with its one
field. Not built yet.

**Problem.** A review card names the task it reviews in `reviews` (decision 5). A window gets that link in `TaskSnapshot.reviews` (14) only,
so when it opens or reloads (`docs/specs/protocol.md`: "The window learns the link on its next snapshot"). In a window that was open when a
flow made the review card, nothing joins the two. When the reviewer then gives the card back with a reason, the reason stands on the review
card in the Backlog, and the card of the work, where the person reads the report and presses Accept, does not mention it (walk t-17045,
find 3).

**Decision.**

1. **One field.** `TaskChanged` gets `optional string reviews = 8`, with the meaning of `TaskSnapshot.reviews`: a task of the same board.
   ADR-0163 Amendment C, part 3, uses the same field so that a flow's review card does not ask the person while its work asks.
2. **Who states it.** The board's writer: the hub for a shared board, the node for its own. It states the link on every change of a card
   that has one, first on the change that makes the card. The link never changes after that, and the hub takes none from a node for a shared
   card. A window drops a link that names the card itself or no task of that project it holds.
3. **What the window says.** On the card of the work, in its review block above **Read report**: "The reviewer gave it back" with the
   reason of its newest review card, while that card is open and carries one. The text is the agent's, so it is shown as untrusted text.
   "Gave it back" is what happened; the window does not say "refused", since a reviewer that could not do the review gives it back too.
   Accept, its place and its presses stay as they are. When the review is given again, or the person decides, the words go with the reason.
4. **What it does not do.** The link shows, and grants nothing: who may review stays the writer's own check. The work does not go back to
   its developer by itself; that is ADR-0169 Amendment F.

**Older sides.** An older window ignores the field. An older hub or node does not send it: absent means "not said", never "no link", so a
window keeps a link it has from a snapshot, and without one shows what it shows today. Stored events of before stay readable. No capability
is needed, since nobody waits for the field.

**Not chosen.** Joining the cards in the window by their title and their maker: two tasks of one title would put the wrong reason beside
Accept. Putting the reason into the run's `last_note` (ADR-0169): that is the flow's own text, and would get a second meaning.

**When built.** Fixtures are added for a `TaskChanged` with and without the link, none is edited; the protocol spec's sentence above changes
in the same commit.
