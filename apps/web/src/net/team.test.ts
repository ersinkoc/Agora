import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import Long from 'long';
import { agora } from '../gen/agora.js';
import { applyEvent, fromSnapshot } from './view';
import { agentRoles, applyTeamChanged, keepTeam, leaderOf, memberFor, rolesByAgent, runBytes, runHex, teamKey, type TeamV } from './team';

const fixture = (path: string) => readFileSync(`../../schema/fixtures/${path}`);
const run = (byte: number) => new Uint8Array(16).fill(byte);
const hex = (byte: number) => runHex(run(byte))!;
const P = 'project-fixture';
const identity = (node: string, agent: string, firstRun: number) => ({ nodeId: node, agentId: agent, firstRunId: run(firstRun) });

describe('ADR-0155 team in the window view', () => {
  it('reads the golden snapshot: assigned roles only, the exact version above 2^53, the agent fields', () => {
    const view = fromSnapshot(agora.v1.Snapshot.decode(fixture('project-team/agora.v1.Snapshot.team.bin')));
    const team = view.teams?.get(teamKey(P, ''));
    expect(team?.version).toBe('9007199254740993');
    // The second row names no role: a member without a role is not a member.
    expect(team?.members).toEqual([{ identity: { node: 'node-new', agent: 'agent-1', firstRun: hex(2) }, role: 'leader', boundRun: hex(3) }]);
    expect(view.agents.get('node-new/agent-1')?.teamRole).toBe('leader');
    expect(view.agents.get('node-old/agent-1')?.teamRole).toBeUndefined();

    const owner = fromSnapshot(agora.v1.Snapshot.decode(fixture('team-transfer/agora.v1.Snapshot.owner.bin')));
    expect(owner.agents.get('node-fixture/agent-1')?.firstRunId).toBe(hex(3));
  });

  it('applies the golden replacement as one change, and only for the exact identity', () => {
    const ev = agora.v1.Event.decode(fixture('project-team/agora.v1.Event.replacement.bin'));
    const view = fromSnapshot({ pos: 10, team: [{ projectId: P, teamVersion: Long.fromString('9007199254740992', true), members: [
      { agent: identity('node-old', 'agent-1', 1), role: agora.v1.TeamRole.TEAM_ROLE_LEADER, boundRunId: run(5) },
      // The same agent id with another first run is another agent: the removal does not touch it.
      { agent: identity('node-old', 'agent-1', 4), role: agora.v1.TeamRole.TEAM_ROLE_REVIEWER },
    ] }] });
    applyEvent(view, 20, ev);
    const team = view.teams?.get(teamKey(P, ''));
    expect(team?.version).toBe('9007199254740993');
    expect(team?.members.map(m => [m.identity.node, m.identity.firstRun, m.role])).toEqual([
      ['node-old', hex(4), 'reviewer'], ['node-new', hex(2), 'leader'],
    ]);
    expect(leaderOf(team)?.identity.node).toBe('node-new');
  });

  it('ignores a change at or below the version held, telling apart versions a number cannot', () => {
    const teams = new Map<string, TeamV>();
    const change = (version: string, role: agora.v1.TeamRole) => ({ projectId: P, teamVersion: Long.fromString(version, true),
      upserted: [{ agent: identity('n', 'a', 1), role }] });
    keepTeam(teams, { projectId: P, writer: '', version: '9007199254740991', members: [] });
    expect(applyTeamChanged(teams, 'hub', change('9007199254740992', agora.v1.TeamRole.TEAM_ROLE_DEVELOPER))).toBe(true);
    // 2^53 and 2^53 + 1 are the same JavaScript number: the newer one must still apply, and the older one must not.
    expect(applyTeamChanged(teams, 'hub', change('9007199254740993', agora.v1.TeamRole.TEAM_ROLE_REVIEWER))).toBe(true);
    expect(teams.get(teamKey(P, ''))?.version).toBe('9007199254740993');
    expect(applyTeamChanged(teams, 'hub', change('9007199254740992', agora.v1.TeamRole.TEAM_ROLE_DEVELOPER))).toBe(false);
    expect(applyTeamChanged(teams, 'hub', change('9007199254740993', agora.v1.TeamRole.TEAM_ROLE_DEVELOPER))).toBe(false);
    expect(teams.get(teamKey(P, ''))?.members[0]?.role).toBe('reviewer');
    expect(applyTeamChanged(teams, 'hub', { ...change('0', agora.v1.TeamRole.TEAM_ROLE_REVIEWER), teamVersion: 0 })).toBe(false);
  });

  it('marks the team stale on a missed version instead of guessing, until a whole team is stated again', () => {
    const teams = new Map<string, TeamV>();
    const member = { identity: { node: 'n', agent: 'a', firstRun: hex(1) }, role: 'developer' as const };
    keepTeam(teams, { projectId: P, writer: '', version: '3', members: [member] });
    const change = (version: number) => ({ projectId: P, teamVersion: version, removed: [identity('n', 'a', 1)], upserted: [{ agent: identity('n', 'b', 2), role: agora.v1.TeamRole.TEAM_ROLE_REVIEWER }] });
    expect(applyTeamChanged(teams, 'hub', change(5))).toBe(true);
    expect(teams.get(teamKey(P, ''))).toEqual({ projectId: P, writer: '', version: '5', members: [], stale: true });
    // The next change does not make the members known again.
    applyTeamChanged(teams, 'hub', change(6));
    expect(teams.get(teamKey(P, ''))).toMatchObject({ version: '6', members: [], stale: true });
    keepTeam(teams, { projectId: P, writer: '', version: '6', members: [member] });
    expect(teams.get(teamKey(P, ''))?.stale).toBeUndefined();
    // With nothing held, a first change is the team's first version only at 1.
    const fresh = new Map<string, TeamV>();
    applyTeamChanged(fresh, 'hub', change(1));
    expect(fresh.get(teamKey(P, ''))?.members.map(m => m.identity.agent)).toEqual(['b']);
    const late = new Map<string, TeamV>();
    applyTeamChanged(late, 'hub', change(4));
    expect(late.get(teamKey(P, ''))?.stale).toBe(true);
  });

  it('marks the team stale instead of showing two leaders after a change', () => {
    const teams = new Map<string, TeamV>();
    const leader = { identity: { node: 'n', agent: 'a', firstRun: hex(1) }, role: 'leader' as const };
    keepTeam(teams, { projectId: P, writer: '', version: '3', members: [leader] });
    // A second leader without the first one's removal is refused as a whole, its other rows too.
    expect(applyTeamChanged(teams, 'hub', { projectId: P, teamVersion: 4, upserted: [
      { agent: identity('n', 'c', 3), role: agora.v1.TeamRole.TEAM_ROLE_REVIEWER },
      { agent: identity('n', 'b', 2), role: agora.v1.TeamRole.TEAM_ROLE_LEADER },
    ] })).toBe(true);
    expect(teams.get(teamKey(P, ''))).toEqual({ projectId: P, writer: '', version: '4', members: [], stale: true });
    expect(leaderOf(teams.get(teamKey(P, '')))).toBeUndefined();
    // Moving the leader in one change (removal, then the new row) applies: removals come first.
    keepTeam(teams, { projectId: P, writer: '', version: '4', members: [leader] });
    expect(applyTeamChanged(teams, 'hub', { projectId: P, teamVersion: 5, removed: [identity('n', 'a', 1)],
      upserted: [{ agent: identity('n', 'b', 2), role: agora.v1.TeamRole.TEAM_ROLE_LEADER }] })).toBe(true);
    expect(teams.get(teamKey(P, ''))?.stale).toBeUndefined();
    expect(leaderOf(teams.get(teamKey(P, '')))?.identity.agent).toBe('b');
    // So does an update of the same member's row to leader again.
    expect(applyTeamChanged(teams, 'hub', { projectId: P, teamVersion: 6,
      upserted: [{ agent: identity('n', 'b', 2), role: agora.v1.TeamRole.TEAM_ROLE_LEADER, boundRunId: run(7) }] })).toBe(true);
    expect(teams.get(teamKey(P, ''))?.members).toHaveLength(1);
  });

  it('takes the hub\'s restatement as the whole team at its version, even over a stale one; never a node\'s', () => {
    const ev = agora.v1.Event.decode(fixture('team-restatements/agora.v1.Event.hub-restatement.bin'));
    const restated = ev.teamChanged!;
    expect(restated.full).toBe(true);
    const at = (teams: Map<string, TeamV>) => teams.get(teamKey(P, 'node-a'));
    const leader = { identity: { node: 'node-a', agent: 'agent-1', firstRun: hex(2) }, role: 'leader' as const };
    // A stale team at version 9 (it missed a change) is made whole again; a member the restatement leaves out is gone.
    const stale = new Map<string, TeamV>();
    keepTeam(stale, { projectId: P, writer: 'node-a', version: '9', members: [], stale: true });
    expect(applyTeamChanged(stale, ev.producerId, restated)).toBe(true);
    expect(at(stale)).toEqual({ projectId: P, writer: 'node-a', version: '9', members: [leader] });
    const held = new Map<string, TeamV>();
    keepTeam(held, { projectId: P, writer: 'node-a', version: '8', members: [{ identity: { node: 'node-a', agent: 'agent-2', firstRun: hex(4) }, role: 'developer' }] });
    expect(applyTeamChanged(held, 'hub', restated)).toBe(true);
    expect(at(held)?.members).toEqual([leader]);
    // An older restatement changes nothing; a node's own full statement never reaches a window's team.
    keepTeam(held, { projectId: P, writer: 'node-a', version: '10', members: [] });
    expect(applyTeamChanged(held, 'hub', restated)).toBe(false);
    const fromNode = new Map<string, TeamV>();
    expect(applyTeamChanged(fromNode, 'node-a', restated)).toBe(false);
    expect(fromNode.size).toBe(0);
    // A restatement naming two leaders shows none: the team waits, stale.
    const two = new Map<string, TeamV>();
    expect(applyTeamChanged(two, 'hub', { ...restated, upserted: [...restated.upserted!, { agent: identity('node-a', 'agent-3', 5), role: agora.v1.TeamRole.TEAM_ROLE_LEADER }] })).toBe(true);
    expect(at(two)).toMatchObject({ version: '9', members: [], stale: true });
    // After it, the writer's next delta applies on top as usual.
    expect(applyTeamChanged(stale, 'hub', { projectId: P, localBoardNodeId: 'node-a', teamVersion: 10,
      upserted: [{ agent: identity('node-a', 'agent-2', 4), role: agora.v1.TeamRole.TEAM_ROLE_REVIEWER }] })).toBe(true);
    expect(at(stale)?.members.map((m) => m.role)).toEqual(['leader', 'reviewer']);
  });

  it('asks the hub for its restatements', () => {
    const sub = agora.v1.Subscribe.decode(fixture('team-restatements/agora.v1.Subscribe.team-restatements.bin'));
    expect(sub.teamRestatements).toBe(true);
    const line = readFileSync('src/net/live.ts', 'utf8').split('\n').find((l) => l.includes('agora.v1.Subscribe.encode('));
    expect(line).toContain('teamRestatements: true');
  });

  it('keeps a local board apart from the shared one, and a node speaks only for its own board', () => {
    const teams = new Map<string, TeamV>();
    const local = { projectId: P, localBoardNodeId: 'alpha', teamVersion: 1, upserted: [{ agent: identity('alpha', 'agent-1', 1), role: agora.v1.TeamRole.TEAM_ROLE_LEADER }] };
    expect(applyTeamChanged(teams, 'beta', local)).toBe(false);
    expect(applyTeamChanged(teams, 'alpha', { ...local, localBoardNodeId: '' })).toBe(false);
    expect(applyTeamChanged(teams, 'alpha', local)).toBe(true);
    expect(teams.has(teamKey(P, 'alpha'))).toBe(true);
    expect(teams.has(teamKey(P, ''))).toBe(false);
  });

  it('matches an agent on its whole identity, or by the run the writer bound when the first run is not known', () => {
    const view = fromSnapshot({ pos: 1, team: [{ projectId: P, teamVersion: 2, members: [
      { agent: identity('n', 'agent-1', 1), role: agora.v1.TeamRole.TEAM_ROLE_LEADER, boundRunId: run(7) },
    ] }] });
    const team = view.teams?.get(teamKey(P, ''));
    expect(memberFor(team, { node: 'n', agent: 'agent-1', firstRun: hex(1) })?.role).toBe('leader');
    // A recreated agent with the same id is not the leader, whatever run it has.
    expect(memberFor(team, { node: 'n', agent: 'agent-1', firstRun: hex(9), run: hex(7) })).toBeUndefined();
    expect(memberFor(team, { node: 'n', agent: 'agent-1', run: hex(7) })?.role).toBe('leader');
    expect(memberFor(team, { node: 'n', agent: 'agent-1', run: hex(8) })).toBeUndefined();
    expect(memberFor(team, { node: 'n', agent: 'agent-1' })).toBeUndefined();
  });

  it('drops malformed rows: short ids, an unknown role, a missing project', () => {
    const view = fromSnapshot({ pos: 1, team: [
      { projectId: P, teamVersion: 1, members: [
        { agent: { nodeId: 'n', agentId: 'a', firstRunId: new Uint8Array(15) }, role: agora.v1.TeamRole.TEAM_ROLE_LEADER },
        { agent: identity('n', 'b', 1), role: 99 as agora.v1.TeamRole },
        { agent: identity('n', 'c', 1), role: agora.v1.TeamRole.TEAM_ROLE_DEVELOPER, boundRunId: new Uint8Array(3) },
      ] },
      { teamVersion: 1, members: [{ agent: identity('n', 'd', 1), role: agora.v1.TeamRole.TEAM_ROLE_LEADER }] },
    ] });
    expect([...(view.teams?.values() ?? [])]).toEqual([{ projectId: P, writer: '', version: '1', members: [
      { identity: { node: 'n', agent: 'c', firstRun: hex(1) }, role: 'developer' },
    ] }]);
  });

  it('keeps the first run across a re-stated process and takes it from a start that says it', () => {
    const view = fromSnapshot({ pos: 1, agents: [{ agentId: 'n/agent-1', nodeId: 'n', running: true, runId: run(5), firstRunId: run(1) }] });
    applyEvent(view, 2, { producerId: 'n', body: 'agentStarted', agentStarted: { agentId: 'agent-1', nodeId: 'n', runId: run(5), sameProcess: true } });
    expect(view.agents.get('n/agent-1')?.firstRunId).toBe(hex(1));
    applyEvent(view, 3, { producerId: 'n', body: 'agentStarted', agentStarted: { agentId: 'agent-1', nodeId: 'n', runId: run(6) } });
    expect(view.agents.get('n/agent-1')?.firstRunId).toBeUndefined();
    applyEvent(view, 4, { producerId: 'n', body: 'agentStarted', agentStarted: { agentId: 'agent-1', nodeId: 'n', runId: run(7), firstRunId: run(1) } });
    expect(view.agents.get('n/agent-1')?.firstRunId).toBe(hex(1));
  });

  it('turns a run id back into its 16 bytes', () => {
    expect(runBytes(hex(171))).toEqual(run(171));
    expect(runHex(new Uint8Array(17))).toBeUndefined();
  });
});

describe('ADR-0155 roles on the Board', () => {
  const run = (byte: number) => new Uint8Array(16).fill(byte);
  const team: TeamV = { projectId: 'p', writer: '', version: '2', members: [
    { identity: { node: 'm1', agent: 'a1', firstRun: runHex(run(1))! }, role: 'leader', boundRun: runHex(run(11)) },
    { identity: { node: 'm1', agent: 'a2', firstRun: runHex(run(2))! }, role: 'developer' },
  ] };

  it('names the agent each role is on, never one of the same id with another first run, and nothing for a stale team', () => {
    const agents = [{ id: 'm1/a1', firstRunId: runHex(run(1)), runId: run(11) }, { id: 'm1/a2', firstRunId: runHex(run(9)), runId: run(12) }];
    expect([...rolesByAgent(team, agents)]).toEqual([['m1/a1', 'leader']]);
    // A window without first runs knows the leader by the run the writer bound; the developer, bound to no run, it cannot tell.
    expect([...rolesByAgent(team, [{ id: 'm1/a1', runId: run(11) }, { id: 'm1/a2', runId: run(12) }])]).toEqual([['m1/a1', 'leader']]);
    expect(rolesByAgent({ ...team, stale: true }, agents).size).toBe(0);
    expect(rolesByAgent(undefined, agents).size).toBe(0);
  });
});

describe('t-5806 roles wherever an agent is named', () => {
  const run = (byte: number) => new Uint8Array(16).fill(byte);
  const one: TeamV = { projectId: 'p', writer: '', version: '2', members: [
    { identity: { node: 'm1', agent: 'a1', firstRun: runHex(run(1))! }, role: 'leader', boundRun: runHex(run(11)) },
    { identity: { node: 'm1', agent: 'a2', firstRun: runHex(run(2))! }, role: 'developer', boundRun: runHex(run(12)) },
  ] };
  const other: TeamV = { projectId: 'q', writer: 'm2', version: '1', members: [
    { identity: { node: 'm2', agent: 'b1', firstRun: runHex(run(3))! }, role: 'reviewer', boundRun: runHex(run(13)) },
  ] };

  it('gives each shown agent its role across every team, and why it is away when its run is not the bound one', () => {
    const agents = [
      { id: 'm1/a1', firstRunId: runHex(run(1)), runId: run(11) },
      // Restarted: the role is kept, the run is another one.
      { id: 'm1/a2', firstRunId: runHex(run(2)), runId: run(99) },
      { id: 'm2/b1', firstRunId: runHex(run(3)), runId: run(13) },
      // The same id with another first run is another agent: no role.
      { id: 'm1/a3', firstRunId: runHex(run(7)), runId: run(17) },
    ];
    expect([...agentRoles([one, other], agents, new Set(['m1']))]).toEqual([
      ['m1/a1', { role: 'leader' }],
      // t-9208: it runs again under a run the role is not given to yet.
      ['m1/a2', { role: 'developer', away: 'restarted' }],
      ['m2/b1', { role: 'reviewer', away: 'offline' }],
    ]);
    // t-17060: the writer took the binding away when the earlier run ended: it runs again all the same.
    const unbound: TeamV = { ...one, members: one.members.map(({ boundRun: _ended, ...m }) => m) };
    expect(agentRoles([unbound], agents, new Set(['m1'])).get('m1/a2')).toEqual({ role: 'developer', away: 'restarted' });
    expect(agentRoles([unbound], [{ ...agents[1]!, runId: undefined }], new Set(['m1'])).get('m1/a2')).toEqual({ role: 'developer', away: 'not-running' });
    // A closed agent keeps its role, away.
    expect(agentRoles([one], [{ ...agents[0]!, closed: true }], new Set(['m1'])).get('m1/a1')).toEqual({ role: 'leader', away: 'not-running' });
  });

  it('names no one for a team this window missed a change of, or with no teams', () => {
    const agents = [{ id: 'm1/a1', firstRunId: runHex(run(1)), runId: run(11) }];
    expect(agentRoles([{ ...one, stale: true }], agents, new Set(['m1'])).size).toBe(0);
    expect(agentRoles(undefined, agents, new Set()).size).toBe(0);
  });

  it('folds projectId in teamKey so keepTeam, applyTeamChanged, and lookups match across remote case (F517101)', () => {
    const teams = new Map<string, TeamV>();
    keepTeam(teams, { projectId: 'github.com/Acme/Repo#root', writer: 'n1', version: '1', members: [] });
    expect(teams.get(teamKey('github.com/acme/repo#root', 'n1'))?.version).toBe('1');
    expect(applyTeamChanged(teams, 'n1', { projectId: 'github.com/acme/repo#root', localBoardNodeId: 'n1', teamVersion: 2 })).toBe(true);
    expect(teams.size).toBe(1);
    expect(teams.get(teamKey('github.com/Acme/Repo#root', 'n1'))?.version).toBe('2');
  });
});
