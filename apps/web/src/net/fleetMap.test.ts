// ADR-0129: the map's layout is a pure function of the fleet: the hub in the middle, the machines on a ring in name order, the agents
// beyond their machine, a helper further out from its parent; a message travels through the hub between two machines.
import { describe, expect, it } from 'vitest';
import type { AgentTileModel } from '../model';
import { meets } from '../office/labelPlace';
import { boards, fromSnapshot } from './view';
import { AGENTS_PER_MACHINE, EXTENT, along, fleetMap, fromHub, mapLabels, mapProjects, route, taskSignals, type MapLabel } from './fleetMap';

const machine = (id: string, online = true) => ({ id, name: id, os: 'linux', online, agentsRunning: 0, lastSeenMs: 1 });
const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel => ({
  id, name: id, accent: 'var(--agent-teal)', machine: id.split('/')[0] as string, machineId: id.split('/')[0], workspace: 'w', state: 'working', preview: '', ...over,
});

describe('the fleet map', () => {
  it('draws the same fleet the same way, whatever order it comes in', () => {
    const ms = [machine('mac'), machine('blackview'), machine('win', false)];
    const as = [agent('mac/a1'), agent('blackview/b1'), agent('blackview/b2', { parentId: 'blackview/b1' }), agent('win/w1')];
    const a = fleetMap(ms, as);
    const b = fleetMap([...ms].reverse(), [...as].reverse());
    expect(a).toEqual(b);
    expect(a.groups.map((m) => m.id)).toEqual(['blackview', 'mac', 'win']);
    expect(a.groups[0]).toMatchObject({ x: 0, y: -230 }); // the first machine straight above the hub
    const win = a.groups[2]!;
    expect(a.edges.find((e) => e.kind === 'link' && e.to.x === win.x && e.to.y === win.y)?.dim).toBe(true);
  });

  it('puts a helper further out than the agent that started it, and everything inside the frame', () => {
    const m = fleetMap([machine('blackview')], [agent('blackview/b1'), agent('blackview/b2', { parentId: 'blackview/b1' }), agent('blackview/b3', { parentId: 'blackview/b2' })]);
    const r = (id: string) => { const p = m.agents.find((x) => x.id === id)!; return Math.hypot(p.x, p.y); };
    expect(r('blackview/b2')).toBeGreaterThan(r('blackview/b1'));
    expect(r('blackview/b3')).toBeGreaterThan(r('blackview/b2'));
    expect(m.agents.find((x) => x.id === 'blackview/b2')?.parent).toBe('blackview/b1');
    for (const p of m.agents) expect(Math.max(Math.abs(p.x), Math.abs(p.y))).toBeLessThanOrEqual(EXTENT);
  });

  it('counts the agents a crowded machine has beyond what it draws, and leaves closed ones out', () => {
    const many = Array.from({ length: AGENTS_PER_MACHINE + 5 }, (_, i) => agent(`mac/a${String(i).padStart(2, '0')}`));
    const m = fleetMap([machine('mac')], [...many, agent('mac/old', { closed: true })]);
    expect(m.agents).toHaveLength(AGENTS_PER_MACHINE);
    expect(m.groups[0]?.hidden).toBe(5);
    expect(m.agents.some((a) => a.id === 'mac/old')).toBe(false);
  });

  it('counts helpers the drawing caps leave out as well as extra top-level agents', () => {
    const tops = Array.from({ length: AGENTS_PER_MACHINE + 1 }, (_, i) => agent(`mac/a${String(i).padStart(2, '0')}`));
    tops.push(agent('mac/child', { parentId: 'mac/a24' }));
    const crowded = fleetMap([machine('mac')], tops);
    expect(crowded.agents).toHaveLength(AGENTS_PER_MACHINE);
    expect(crowded.agents.some((a) => a.id === 'mac/child')).toBe(false);
    expect(crowded.groups[0]?.hidden).toBe(2);

    const chain = [agent('mac/d0'), agent('mac/d1', { parentId: 'mac/d0' }), agent('mac/d2', { parentId: 'mac/d1' }), agent('mac/d3', { parentId: 'mac/d2' })];
    const deep = fleetMap([machine('mac')], chain);
    expect(deep.agents.map((a) => a.id)).toEqual(['mac/d0', 'mac/d1', 'mac/d2']);
    expect(deep.groups[0]?.hidden).toBe(1);
  });

  it('routes a message straight on one machine and through the hub between two', () => {
    const m = fleetMap([machine('a'), machine('b')], [agent('a/1'), agent('a/2'), agent('b/1')]);
    expect(route(m, 'a/1', 'a/2')).toHaveLength(2);
    const across = route(m, 'a/1', 'b/1')!;
    expect(across).toHaveLength(5);
    expect(across[2]).toEqual(m.hub);
    expect(route(m, 'a/1', 'nobody')).toBeUndefined();
    expect(along([{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 10, y: 10 }], 0.75)).toEqual({ x: 10, y: 5 });
    expect(along([{ x: 0, y: 0 }, { x: 10, y: 0 }], 2)).toEqual({ x: 10, y: 0 });
  });

  it('lays out 100 agents once each by machine and by project', () => {
    const ms = Array.from({ length: 10 }, (_, i) => machine(`m${i}`));
    const as = Array.from({ length: 100 }, (_, i) => agent(`m${i % 10}/a${i}`));
    const projects = as.map((agent, index) => ({ ...agent, projectId: `p${index % 10}`, project: `Project ${index % 10}` }));
    for (const [grouping, fleet] of [['machines', as], ['projects', projects]] as const) {
      const map = fleetMap(ms, fleet, grouping);
      expect(map.groups).toHaveLength(10);
      expect(map.agents.map((a) => a.id).sort()).toEqual(fleet.map((a) => a.id).sort());

      // scripts/local-ci.sh repeats this file alone with the original per-layout budget.
      if (process.env.AGORA_WEB_TIMING !== '1') continue;
      const at = performance.now();
      for (let i = 0; i < 50; i++) fleetMap(ms, fleet, grouping);
      expect((performance.now() - at) / 50).toBeLessThan(4);
    }
  });

  it('groups a project across machines and puts agents without a project in Other', () => {
    const ms = [machine('mac'), machine('win')];
    const agents = [agent('mac/a', { projectId: 'p' }), agent('win/a', { projectId: 'p' }), agent('win/b')];
    const map = fleetMap(ms, agents, 'projects', [{ id: 'p', name: 'Project' }, { id: 'q', name: 'Quiet project' }]);
    expect(map.groups.map((group) => group.id)).toEqual(['p', 'q', '']);
    expect(map.agents.map((agent) => [agent.group, agent.machineName])).toEqual([['p', 'mac'], ['p', 'win'], ['', 'win']]);
    expect(map.edges).toHaveLength(map.groups.length + map.agents.length);
    expect(route(map, 'mac/a', 'win/a')).toHaveLength(2);
    expect(route(map, 'win/a', 'win/b')?.[2]).toBe(map.hub);
  });

  it('fits labels without overlap up to 50 agents and puts agents that need you first', () => {
    const candidates: MapLabel[] = Array.from({ length: 50 }, (_, index) => {
      const angle = index * 2 * Math.PI / 50;
      return { x: 180 + Math.cos(angle) * 112, y: 200 + Math.sin(angle) * 112, w: 90, h: 22,
        key: String(index), kind: 'agent', direction: angle, state: index % 8 === 0 ? 'needs-you' : 'idle' };
    });
    const nodes = candidates.map(({ x, y }) => ({ x, y, w: 20, h: 20 }));
    for (let count = 1; count <= 50; count++) {
      const labels = mapLabels(candidates.slice(0, count), nodes.slice(0, count), 360, 400, 'all');
      expect(labels[0]?.key).toBe('0');
      expect(labels.every((label, index) => ![...nodes.slice(0, count), ...labels.slice(index + 1)].some((box) => meets(box, label)))).toBe(true);
    }
    const busiest = mapLabels(candidates, nodes, 360, 400, 'busiest');
    expect(busiest.length).toBeGreaterThan(0);
    expect(busiest.every((label) => label.state === 'needs-you')).toBe(true);
    expect(mapLabels(candidates, nodes, 360, 400, 'none')).toEqual([]);
  });

  it('sends a task or a handoff from the hub, once per owner and once per delivery', () => {
    const m = fleetMap([machine('a')], [agent('a/1')]);
    expect(fromHub(m, 'a/1')).toHaveLength(3);
    expect(fromHub(m, '1')?.[2]).toEqual(m.agents[0]); // a machine's own id
    expect(fromHub(m, 'b/9')).toBeUndefined();
    const boards = [{ tasks: [
      { id: 'p/t1', title: 'Fix login', ownerId: 'a/1', handoffs: [{ id: 'h1', receiver: 'a/1', state: 'delivered' }, { id: 'h2', receiver: 'a/1', state: 'waiting' }] },
      { id: 'p/t2', title: 'Unowned' },
    ] }];
    const s = taskSignals(boards);
    expect(s.map((x) => x.key.split('\u0000')[0])).toEqual(['task', 'handoff']);
    expect(s.every((x) => x.to === 'a/1' && x.words === 'Fix login')).toBe(true);
  });

  it('does not signal a finished task whose last owner is still on the board', () => {
    const snapshot = (done: boolean) => ({
      tasks: [{ projectId: 'p', taskId: 't1', title: 'Fix login', claimedByAgentId: 'a/1', done }],
    });
    const signals = (done: boolean) => taskSignals(boards(fromSnapshot(snapshot(done))));
    expect(signals(false)).toEqual([{ key: 'task\u0000p/t1\u0000a/1', to: 'a/1', words: 'Fix login' }]);
    const board = boards(fromSnapshot(snapshot(true)))[0]!;
    expect(board.tasks[0]).toMatchObject({ id: 'p/t1', status: 'done', ownerId: 'a/1' });
    expect(taskSignals([board])).toEqual([]);
  });

  it('groups projects across folded remote case in mapProjects and fleetMap (F517106)', () => {
    const fleet = [
      agent('n1/a1', { machineId: 'n1', machine: 'box1', projectId: 'github.com/Acme/Repo#root', project: 'Repo' }),
      agent('n2/a2', { machineId: 'n2', machine: 'box2', projectId: 'github.com/acme/repo#root', project: 'Repo' }),
    ];
    expect(mapProjects([{ id: 'github.com/acme/repo#root', name: 'Repo' }], fleet)).toHaveLength(1);
    const map = fleetMap([], fleet, 'projects', [{ id: 'github.com/acme/repo#root', name: 'Repo' }]);
    expect(map.groups).toHaveLength(1);
    expect(map.groups[0]?.id).toBe('github.com/acme/repo#root');
    expect(map.agents).toHaveLength(2);
  });
});
