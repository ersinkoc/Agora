import { TeamContext, type TeamSource, useTeamTab } from './teamSource';
import { describe, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import type { AgentTileModel } from '../model';
import type { BoardModel } from '../net/view';
import { runHex, teamKey, teamRows, type TeamV } from '../net/team';
import { ProjectTeam } from './ProjectTeam';

const run = (byte: number) => new Uint8Array(16).fill(byte);
const hex = (byte: number) => runHex(run(byte))!;
const board: BoardModel = { projectId: 'p', project: 'proj', folders: [], tasks: [], leases: [] };
const agent = (node: string, id: string, extra: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id: `${node}/${id}`, name: `${id} name`, accent: '#888', machine: `${node} host`, machineId: node, workspace: '', state: 'idle', preview: '', ...extra });
const team: TeamV = { projectId: 'p', writer: '', version: '3', members: [
  { identity: { node: 'm2', agent: 'agent-2', firstRun: hex(2) }, role: 'reviewer' },
  { identity: { node: 'm1', agent: 'agent-1', firstRun: hex(1) }, role: 'leader', boundRun: hex(11) },
  { identity: { node: 'm3', agent: 'agent-3', firstRun: hex(3) }, role: 'developer', boundRun: hex(13) },
  { identity: { node: 'm1', agent: 'agent-4', firstRun: hex(4) }, role: 'communications' },
] };

describe('ADR-0155 Team rows', () => {
  it('puts the leader first and says which role runs live, which does not, and which machine is offline', () => {
    const agents = [
      agent('m1', 'agent-1', { firstRunId: hex(1), runId: run(11) }),
      agent('m2', 'agent-2', { firstRunId: hex(2), runId: run(12) }),
      agent('m3', 'agent-3', { firstRunId: hex(3), runId: run(13) }),
    ];
    const rows = teamRows(team, agents, new Set(['m1', 'm2']));
    expect(rows.map(r => [r.member.identity.agent, r.member.role, r.state, r.agent?.id])).toEqual([
      ['agent-1', 'leader', 'live', 'm1/agent-1'],
      ['agent-3', 'developer', 'offline', 'm3/agent-3'],
      ['agent-2', 'reviewer', 'not-running', 'm2/agent-2'],
      ['agent-4', 'communications', 'unseen', undefined],
    ]);
  });

  it('never takes an agent of the same id with another first run for the member, and an ended run is not live', () => {
    const rows = teamRows(team, [agent('m1', 'agent-1', { firstRunId: hex(9), runId: run(11) })], new Set(['m1']));
    expect(rows[0]).toMatchObject({ state: 'unseen' });
    const ended = teamRows(team, [agent('m1', 'agent-1', { firstRunId: hex(1), runId: run(11), closed: true })], new Set(['m1']));
    expect(ended[0]).toMatchObject({ state: 'not-running' });
    // A window without first runs knows a member only by the run the writer bound.
    const member = teamRows(team, [agent('m1', 'agent-1', { runId: run(11) })], new Set(['m1']));
    expect(member[0]).toMatchObject({ state: 'live' });
  });
});

describe('ADR-0155 Team tab', () => {
  const source = (extra: Partial<TeamSource> = {}): TeamSource => ({ teams: new Map([[teamKey('p', ''), team]]), agents: [agent('m1', 'agent-1', { firstRunId: hex(1) })], online: new Set(['m1']), speaks: (b) => !b.writer, ...extra });
  function Probe({ b }: { b: Pick<BoardModel, 'writer' | 'teamWriter'> }) { return <>{String(useTeamTab(b))}</>; }

  it('is offered only where the board writer speaks team.v1', () => {
    expect(renderToStaticMarkup(<Probe b={{}} />)).toBe('false');
    expect(renderToStaticMarkup(<TeamContext.Provider value={source()}><Probe b={{}} /></TeamContext.Provider>)).toBe('true');
    expect(renderToStaticMarkup(<TeamContext.Provider value={source()}><Probe b={{ writer: { id: 'm1', name: 'm1' } }} /></TeamContext.Provider>)).toBe('false');
  });

  it('shows the leader not running, the roles, and no words for the internals', () => {
    const html = renderToStaticMarkup(<TeamContext.Provider value={source()}><ProjectTeam board={board} machines={[{ id: 'm2', name: 'beta' }]} /></TeamContext.Provider>);
    expect(html).toContain('data-team-member="m1/agent-1" data-team-state="not-running"');
    expect(html).toContain('Leader not running');
    // The version this window holds, which its next change expects: a member shows "not running" from the agent's own end, which
    // can come before the writer's statement that unbinds it (e2e-team waits for this version before it changes the leader).
    expect(html).toContain('data-team-version="3"');
    expect(html).toContain('agent-2 on beta');
    expect(html).not.toMatch(/grant|binding|mesh/i);
    const empty = renderToStaticMarkup(<TeamContext.Provider value={source({ teams: new Map() })}><ProjectTeam board={board} machines={[]} /></TeamContext.Provider>);
    expect(empty).toContain('No leader yet');
    const stale = renderToStaticMarkup(<TeamContext.Provider value={source({ teams: new Map([[teamKey('p', ''), { ...team, members: [], stale: true }]]) })}><ProjectTeam board={board} machines={[]} /></TeamContext.Provider>);
    expect(stale).toContain('Reload the page');
  });

  it('on the hub\'s copy of a project whose team its machine\'s board keeps, shows that team, and no tab beside that board (t-2981)', () => {
    const local = source({ teams: new Map([[teamKey('p', 'm1'), { ...team, writer: 'm1' }]]) });
    const html = renderToStaticMarkup(<TeamContext.Provider value={local}><ProjectTeam board={{ ...board, teamWriter: 'm1' }} machines={[{ id: 'm2', name: 'beta' }]} /></TeamContext.Provider>);
    expect(html).toContain('data-team-member="m1/agent-1"');
    expect(html).not.toContain('No leader yet');
    expect(renderToStaticMarkup(<TeamContext.Provider value={local}><Probe b={{ teamWriter: 'm1' }} /></TeamContext.Provider>)).toBe('true');
    expect(renderToStaticMarkup(<TeamContext.Provider value={local}><Probe b={{ teamWriter: null }} /></TeamContext.Provider>)).toBe('false');
  });
});

// t-13635 (follow-ups: "a second machine's team cannot join a board that writes a team"): a machine's own Review list that has roles
// while the project's shared list has a team stays on its own; its Team tab says so, what to do, and that its tasks then join. Only there.
describe('a machine\'s own list that waits for its roles', () => {
  const mine: BoardModel = { ...board, writer: { id: 'm1', name: 'alpha' }, reviewEnabled: true };
  const own: TeamV = { projectId: 'p', writer: 'm1', version: '3', members: [{ identity: { node: 'm1', agent: 'agent-1', firstRun: hex(1) }, role: 'leader' }] };
  const shared: TeamV = { projectId: 'p', writer: '', version: '2', members: [] };
  const draw = (b: BoardModel, teams: [string, TeamV][]) => renderToStaticMarkup(<TeamContext.Provider value={{ teams: new Map(teams), agents: [], online: new Set(['m1']), speaks: () => true }}>
    <ProjectTeam board={b} machines={[{ id: 'm1', name: 'alpha' }]} /></TeamContext.Provider>);
  it('says on its own Team tab that its tasks stay on its own list, and what joins them', () => {
    const html = draw(mine, [[teamKey('p', 'm1'), own], [teamKey('p', ''), shared]]);
    expect(html).toContain('data-team-own-list-waits=""');
    expect(html).toContain('These tasks are still on alpha');
  });
  it('says nothing once its roles are cleared, with no shared team, on the shared list, or on a list for the team alone', () => {
    expect(draw(mine, [[teamKey('p', 'm1'), { ...own, version: '4', members: [] }], [teamKey('p', ''), shared]])).not.toContain('data-team-own-list-waits');
    expect(draw(mine, [[teamKey('p', 'm1'), own]])).not.toContain('data-team-own-list-waits');
    expect(draw(mine, [[teamKey('p', 'm1'), own], [teamKey('p', ''), { ...shared, version: '0' }]])).not.toContain('data-team-own-list-waits');
    expect(draw(board, [[teamKey('p', 'm1'), own], [teamKey('p', ''), shared]])).not.toContain('data-team-own-list-waits');
    expect(draw({ ...mine, reviewEnabled: false, teamOnly: true }, [[teamKey('p', 'm1'), own], [teamKey('p', ''), shared]])).not.toContain('data-team-own-list-waits');
  });
});
