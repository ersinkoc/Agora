import { describe, expect, it } from 'vitest';
import type { AgentTileModel } from '../model';
import type { TeamMemberV, TeamRoleName, TeamV } from './team';
import { teamGraph, type TeamGraphInput } from './teamGraph';
import type { BoardModel } from './view';

// t-5807: the Map's Team tab draws what `teamGraph` gives it. These pin who goes where, the order, the filters and the per-card facts.

const hex = (n: number) => n.toString(16).padStart(32, '0');
const run = (n: number) => Uint8Array.from(hex(n).match(/../g)!.map((b) => parseInt(b, 16)));
const agent = (node: string, id: string, name: string, over: Partial<AgentTileModel> = {}): AgentTileModel => ({
  id: `${node}/${id}`, machineId: node, name, accent: '#fff', machine: node, workspace: '/w', state: 'idle', preview: '', projectId: 'p1', ...over,
});
const member = (node: string, id: string, role: TeamRoleName, bound?: number, first = 1): TeamMemberV => ({
  identity: { node, agent: id, firstRun: hex(first) }, role, ...(bound !== undefined ? { boundRun: hex(bound) } : {}),
});
const team = (members: TeamMemberV[], over: Partial<TeamV> = {}): TeamV => ({ projectId: 'p1', writer: '', version: '3', members, ...over });
const online = new Set(['laptop', 'build']);

const fleet = [
  agent('laptop', 'a1', 'claude · amber', { runId: run(11), firstRunId: hex(1) }),
  agent('build', 'a2', 'codex · teal', { runId: run(12), firstRunId: hex(1) }),
  agent('laptop', 'a3', 'claude · sky', { closed: true, firstRunId: hex(1) }),
  agent('build', 'a4', 'Aider · rose', { runId: run(14), firstRunId: hex(1) }),
  agent('laptop', 'a5', 'bystander', { runId: run(15), firstRunId: hex(1) }),
  agent('laptop', 'x9', 'other project', { projectId: 'p2', runId: run(19) }),
];
const theTeam = team([
  member('laptop', 'a1', 'leader', 11),
  member('build', 'a2', 'developer', 12),
  member('laptop', 'a3', 'developer'),
  member('build', 'a4', 'reviewer', 99),
]);
const base: TeamGraphInput = { projectId: 'p1', team: theTeam, agents: fleet, online };
const ids = (g: ReturnType<typeof teamGraph>) => g.columns.map((c) => [c.role, c.nodes.map((n) => n.id)]);

describe('teamGraph board facts for a member with no agent tile', () => {
  const board: Pick<BoardModel, 'tasks' | 'leases'> = {
    tasks: [{ id: 'k9', taskId: 't-9', title: 'Fix signing', status: 'claimed', owner: 'build/gone', ownerId: 'build/gone' }],
    leases: [
      { path: 'src/b.rs', holder: 'build/gone', holderId: 'build/gone', expiresAtMs: 1 },
      { path: 'src/a.rs', holder: 'build/gone', holderId: 'build/gone', expiresAtMs: 1 },
    ],
  };

  it('keeps the card and paths held by the member identity', () => {
    const g = teamGraph({ ...base, team: team([member('build', 'gone', 'developer')]), agents: [], board });
    const n = g.columns[0]?.nodes[0];
    expect(n).toMatchObject({ id: 'build/gone', running: false });
    expect(n?.task).toEqual({ id: 'k9', taskId: 't-9', title: 'Fix signing' });
    expect(n?.leases).toEqual(['src/a.rs', 'src/b.rs']);
  });
});

describe('teamGraph', () => {
  it('puts the leader on top, a column per role in the team\'s order, and the project\'s other agents under No role', () => {
    const g = teamGraph(base);
    expect(g.leader?.id).toBe('laptop/a1');
    expect(ids(g)).toEqual([
      ['developer', ['laptop/a3', 'build/a2']],
      ['reviewer', ['build/a4']],
      ['none', ['laptop/a5']],
    ]);
    expect(g.empty).toBe(false);
  });

  it('gives the same graph for the same input in any order', () => {
    const shuffled = teamGraph({ ...base, agents: [...fleet].reverse(), team: team([...theTeam.members].reverse()) });
    expect(shuffled).toEqual(teamGraph(base));
  });

  it('marks who runs and whose role is bound to the live run; a stopped agent stays, not running', () => {
    const g = teamGraph(base);
    const all = g.columns.flatMap((c) => c.nodes);
    const by = (id: string) => all.find((n) => n.id === id)!;
    expect(g.leader).toMatchObject({ running: true, bound: true, state: 'live' });
    expect(by('build/a2')).toMatchObject({ running: true, bound: true });
    expect(by('laptop/a3')).toMatchObject({ running: false, bound: false });
    // Its role is bound to another run than the live one.
    expect(by('build/a4')).toMatchObject({ running: true, bound: false, state: 'not-running' });
    expect(by('laptop/a5').member).toBeUndefined();
  });

  it('says the card each agent holds and the paths it holds leases on', () => {
    const board: Pick<BoardModel, 'tasks' | 'leases'> = {
      tasks: [
        { id: 'k1', taskId: 't-1', title: 'Fix login', status: 'claimed', owner: 'codex · teal', ownerId: 'build/a2' },
        { id: 'k2', taskId: 't-2', title: 'Done one', status: 'done', owner: 'codex · teal', ownerId: 'build/a2' },
      ],
      leases: [
        { path: 'src/b.rs', holder: 'codex · teal', holderId: 'build/a2', expiresAtMs: 1 },
        { path: 'src/a.rs', holder: 'codex · teal', holderId: 'build/a2', expiresAtMs: 1 },
      ],
    };
    const n = teamGraph({ ...base, board }).columns[0]!.nodes.find((x) => x.id === 'build/a2')!;
    expect(n.task).toEqual({ id: 'k1', taskId: 't-1', title: 'Fix login' });
    expect(n.leases).toEqual(['src/a.rs', 'src/b.rs']);
  });

  it('filters by machine and to running agents, and always keeps the leader', () => {
    expect(ids(teamGraph({ ...base, machine: 'build' }))).toEqual([['developer', ['build/a2']], ['reviewer', ['build/a4']]]);
    expect(teamGraph({ ...base, machine: 'build' }).leader?.id).toBe('laptop/a1');
    expect(ids(teamGraph({ ...base, runningOnly: true }))).toEqual([['developer', ['build/a2']], ['reviewer', ['build/a4']], ['none', ['laptop/a5']]]);
  });

  it('draws a member this window shows no agent for by its identity', () => {
    const g = teamGraph({ ...base, team: team([...theTeam.members, member('build', 'gone', 'communications', 7)]) });
    expect(g.columns.find((c) => c.role === 'communications')?.nodes[0]).toMatchObject({ id: 'build/gone', running: false, state: 'unseen' });
  });

  it('with no team, or a stale one, puts every agent of the project under No role', () => {
    for (const t of [undefined, team(theTeam.members, { stale: true })]) {
      const g = teamGraph({ ...base, ...(t ? { team: t } : { team: undefined }) });
      expect(g.leader).toBeUndefined();
      expect(ids(g)).toEqual([['none', ['build/a4', 'laptop/a5', 'laptop/a1', 'laptop/a3', 'build/a2']]]);
    }
    expect(teamGraph({ ...base, team: team(theTeam.members, { stale: true }) }).stale).toBe(true);
  });

  it('is empty for a project with neither members nor agents', () => {
    expect(teamGraph({ projectId: 'p3', agents: fleet, online })).toMatchObject({ empty: true, columns: [] });
  });
});
