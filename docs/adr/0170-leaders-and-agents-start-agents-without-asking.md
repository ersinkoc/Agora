# 0170. A leader starts agents on any machine and every agent starts helpers, without asking, inside the owner's start grant and the plan limits

Status: Accepted 2026-12-10, with its schema (the maintainer's explicit answer to agent-224 in chat, 2026-12-10: "Evet")
Date: 2026-12-10

Accepted with the schema of the Consequences; the open questions' proposed answers stand (6 running agents per machine, the owner
may change it; `leader` and `any` both on; 80 % of the window).

Proposed by blackview/agent-224 (project leader) from the maintainer's request in chat, 2026-12-10: "an agent that starts an agent
through the mesh sends its text as given; the agent always starts in yolo mode; a start by a person needs the approval, but a start the
leader decides needs no question; the leader may start agents on every machine as it likes (when the settings allow it); every agent may
make helpers under it; no restriction, but quota-controlled so many agents do not melt our plans."

Changes [ADR-0057](0057-agents-start-agents.md) (agents start agents: every start approved, or a scoped grant per session),
[ADR-0059](0059-launch-options-and-skipping-permissions.md) decision 5 (helpers never inherit skipping permissions; a grant never covers
it), [ADR-0119](0119-a-helper-started-on-another-machine.md) (a helper on another machine, decided by that machine's person) and
[ADR-0155](0155-project-leaders-roles-and-presets.md) point 3 (a leader's grant never carries starting an agent). Keeps
[ADR-0020](0020-approval-authority.md): the hub cannot widen a node's policy, so every machine's owner signs the start grant on that
machine ahead of time, and the node verifies it. Uses [ADR-0156](0156-plan-limits-for-a-project-and-handing-a-task-on-at-a-checkpoint.md)
(plan limits, `quota_status`) for the quota.

## Context

Today a leader that wants a helper calls `agent_start`, and the start waits until a person approves the card. With four machines and
a leader working through the night, starts wait for hours. The helper starts without `skip-permissions` unless the person ticks it,
so it then stops at every tool call and waits for a person again. The maintainer wants the leader to run the team on its own and wants
the cost bounded by the plans (subscription quotas) instead of by questions. Concurrency also needs a bound for the machine itself:
blackview locked up on 2026-11-22 with about ten agents running at once.

## Decision

1. **The prompt is delivered as given.** The helper's first prompt is the `prompt` of `agent_start`, byte for byte, typed as its first
   turn once the kind is ready (as built today). The person's card and the audit show that exact text. Nothing is added in front of it.

2. **A start by a person is approved as today.** A person starting an agent in the window, the TUI or the CLI is already the decision;
   an `agent_start` that a person's own prompt asked for in the window keeps its card. Nothing below changes that.

3. **An owner-signed start grant per machine.** In Settings → Agents, a machine's owner may turn on "Agents may start agents on this
   machine". The owner signs, on that node (ADR-0020), a start grant that names:
   - who may start: `leader` (the project's bound leader run, ADR-0155) and/or `any` (every agent of the project, for helpers);
   - the kinds allowed (default: every kind installed on the machine);
   - the folders allowed (default: the project's folder on that machine);
   - whether helpers start with `skip-permissions` (default: yes, decision 4);
   - an end (default 7 days, at most 30) and the limits of decision 5.
   The grant is kept and checked on the target node; the hub only carries it. A start covered by a grant needs no card and no question:
   the node starts the agent and the window shows it at once, marked "started by <agent>". A start not covered (another folder, a kind
   left out, a machine without a grant, or a grant that ended) is refused with a stable code (`agent.start_not_granted`); it never
   falls back to a card that waits silently. The owner can end the grant at any time; ending it does not stop agents already running.

4. **Helpers start in "Don't ask" mode when the grant says so.** A start covered by a grant with `skip_permissions = yes` starts the kind
   with its `skip-permissions` launch option (ADR-0059), and the agent carries the same badge as any agent that skips permissions. A
   machine whose node policy is `forbid` or `confined_only` (ADR-0059) keeps that policy: the grant cannot widen it, and the start is
   refused with `agent.start_policy` rather than started differently. This replaces ADR-0059 decision 5 for granted starts only.

5. **No depth limit, but a quota and a machine limit.** Any agent the grant covers may start helpers, and helpers may start helpers,
   with no depth limit. Every start is checked first against:
   - **the plan** (ADR-0156): the start is refused with `agent.start_quota` when `quota_status` says the kind's route is at or over the
     grant's threshold (default 80 % of the current window), or when the plan's level is unknown for longer than 10 minutes;
   - **the machine**: at most N agents running on the machine at once (default 6; the owner sets it), and at most M started by
     agents in one hour per project (default 20);
   - **the rate**: at most one start every 10 s per asking agent.
   A refusal says which limit and when it frees. The leader sees the limits in `quota_status` and plans around them.

6. **Every start is visible and can be stopped.** The window shows the tree of who started whom (the Team tab of t-5807 draws it). One
   action, "Stop the agents started by agents", stops every agent a grant started on that machine. Starts, refusals and grant changes
   are audited with the asking agent, the target machine and the prompt's hash.

7. **Mesh messages stay untrusted.** An agent never starts another agent only because a message asked it to; a start is the asking
   agent's own decision, and the grant, the quota and the policy are checked on the target node whatever the asker's reason.

## Consequences

- A leader can run the team across machines without anyone at the keyboard; the cost is bounded by plans and machine limits instead of
  questions.
- An agent with `skip-permissions` can start more such agents. A prompt injection reaching one agent can spread, bounded only by the
  grant (machines, folders, kinds, end) and the limits of decision 5. The threat model gets a row for it, with the owner's off switch
  and the stop action as the response.
- Schema: a start grant (new signed bytes, `agora-start-grant-v1`), `AgentStart` with the grant's id instead of a per-start
  approval, and three error codes. The protocol change needs the maintainer's explicit OK.
- The window gains the Settings section, the "started by" mark and the stop action; the TUI shows the mark.

## Steps

1. Schema and signed bytes; error codes; threat-model row.
2. Node: grant storage and check, limits, quota check through the hub's `quota_status`, start without a card, audit.
   The plan check reads the machine's own newest readings of the kind's plan, not the hub's `quota_status` (agent-224's D1, 2026-12-10):
   a node must decide a start while the hub is away; `protocol.md` "The start grant" says the rule.
3. Hub: relay the grant and the start to the target node; keep no secrets.
4. Window: Settings section (sign, end), "started by" mark, stop action; TUI mark.
5. End to end with `agora-fake-agent` on two nodes: granted start, refused start for each limit, policy `forbid` kept.

Built (t-5861, 2026-12-11): step 1 the schema (9dbce83f3); step 2 the node (e289e4afa, 520bdde04 the hub's commands, fe83a4b6e a start
carried from another machine); step 3 the hub (it agrees on `agent.start_grant.v1`, keeps a member's grant list free of start grants,
and names a carried start's project itself); step 4 the window (the machine card, its dialog and confirms, the line in Team); step 5
`crates/agora/tests/hub_dial.rs` `an_agent_starts_agents_on_another_machine_under_the_owners_start_grant` (the grant set through the
hub, a start with no card, a folder and a full machine refused with their codes and params, `forbid` kept, the stop). The end to end
found that a carried start's refusal reached the asking agent without its params; the node now passes the target's error as it came.

## Open questions

1. Default machine limit: 6 running agents? (Proposed: 6 on blackview, the owner may raise it per machine.)
2. Should `any` (every agent may start helpers) be on by default when the owner turns the grant on, or only `leader`? (Proposed: both,
   as the maintainer asked.)
3. Quota threshold 80 % of the window? (Proposed: 80 %, per grant.)
