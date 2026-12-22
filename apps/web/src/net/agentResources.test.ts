// ADR-0197 (t-11669 step 1): an agent's figures from the hub's snapshot and events, the words for them, and the machine table's sums.
import { beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { HISTORY_MAX, cpuWords, cpusWords, figureWords, machineTable, resourcesOf, staleResources, withHistory, type AgentResourcesV, type TableRow } from './agentResources';
import { applyEvent, emptyView, fromSnapshot, tiles, type MachineFigures } from './view';

const MB = 1024 ** 2;
const GB = 1024 ** 3;
beforeEach(() => setLanguage('en'));
const read = (over: Partial<AgentResourcesV> = {}): AgentResourcesV => ({ cpuPermille: 120, memoryBytes: 1.2 * GB, memoryPeakBytes: 1.9 * GB, processes: 14, outliving: 0, children: [], atMs: 1000, ...over });

describe('a reading from the wire', () => {
  it('is nothing when there is none or it holds no process', () => {
    expect(resourcesOf(undefined)).toBeUndefined();
    expect(resourcesOf(null)).toBeUndefined();
    expect(resourcesOf({})).toBeUndefined();
    expect(resourcesOf({ cpuPermille: 50, processes: 0, memoryBytes: 0 })).toBeUndefined();
  });

  it('is kept when only one of the processes and the memory is 0: it is a reading, not an absence', () => {
    expect(resourcesOf({ processes: 0, memoryBytes: 1000 })).toMatchObject({ processes: 0, memoryBytes: 1000 });
    expect(resourcesOf({ processes: 2, memoryBytes: 0 })).toMatchObject({ processes: 2, memoryBytes: 0 });
  });

  it('is bounded: a share over 1000, a peak under the figure, outliving over the processes, 3 children, names cut by characters', () => {
    const r = resourcesOf({ cpuPermille: 5000, memoryBytes: 10 * MB, memoryPeakBytes: 1, processes: 4, outliving: 9, atMs: 77,
      children: [{ name: 'cargo', ageS: 180, cpuPermille: 90 }, { name: '', ageS: 1 }, { name: 'é'.repeat(100), ageS: 5, cpuPermille: 2000 }, { name: 'c' }, { name: 'd' }] });
    expect(r).toMatchObject({ cpuPermille: 1000, memoryBytes: 10 * MB, memoryPeakBytes: 10 * MB, processes: 4, outliving: 4, atMs: 77 });
    expect(r?.children.map((c) => c.name.length)).toEqual([5, 64]);
    expect(r?.children[1]).toMatchObject({ cpuPermille: 1000 });
  });

  it('hides what the window hides in a program name', () => {
    expect(resourcesOf({ processes: 1, children: [{ name: 'a‮b' }] })?.children[0]?.name).not.toContain('‮');
  });
});

describe('the words', () => {
  it('say "<1%" for a share above 0 and below 1 %, "0%" only for nothing', () => {
    expect(cpuWords(0)).toBe('0%');
    expect(cpuWords(4)).toBe('<1%');
    expect(cpuWords(10)).toBe('1%');
    expect(cpuWords(124)).toBe('12%');
    expect(cpuWords(1000)).toBe('100%');
  });
  it('make one figure in every place, in both languages', () => {
    expect(figureWords(read())).toBe('12% CPU · 1.2 GB');
    setLanguage('tr');
    expect(figureWords(read())).toBe('%12 CPU · 1,2 GB');
  });
  it('give the share in CPUs for a tooltip, and nothing without the machine\'s count', () => {
    expect(cpusWords(190, 10)).toBe('about 1.9 CPUs');
    expect(cpusWords(100, 10)).toBe('about 1 CPU');
    expect(cpusWords(190, 0)).toBeUndefined();
    expect(cpusWords(0, 8)).toBeUndefined();
    expect(cpusWords(5, 8)).toBe('about <0.1 CPUs');
  });
  it('call a reading stale after 2 minutes', () => {
    expect(staleResources(read({ atMs: 1000 }), 120_999)).toBe(false);
    expect(staleResources(read({ atMs: 1000 }), 121_001)).toBe(true);
    expect(staleResources(read({ atMs: 0 }), 999_999)).toBe(false);
  });
});

const figures = (over: Partial<MachineFigures> = {}): MachineFigures => ({ cpuCount: 16, cpuBusy: 410, memTotal: 27 * GB, memAvailable: 13 * GB, disks: [], workspaces: 0, atMs: 1, ...over });
const row = (id: string, name: string, cpuPermille: number, memoryBytes: number): TableRow => ({ id, name, resources: read({ cpuPermille, memoryBytes, processes: 2 }) });

describe('a machine\'s table', () => {
  const agents = [row('n/b', 'beta', 40, 640 * MB), row('n/a', 'alpha', 120, 1.2 * GB), row('n/c', 'gamma', 4, 210 * MB), row('n/d', 'delta', 40, 2 * GB)];
  it('sorts by CPU, then memory or name, ties by name so rows do not jump', () => {
    expect(machineTable(agents, undefined).rows.map((r) => r.name)).toEqual(['alpha', 'beta', 'delta', 'gamma']);
    expect(machineTable(agents, undefined, 'memory').rows.map((r) => r.name)).toEqual(['delta', 'alpha', 'beta', 'gamma']);
    expect(machineTable(agents, undefined, 'name').rows.map((r) => r.name)).toEqual(['alpha', 'beta', 'delta', 'gamma']);
  });
  it('sums the agents and says the rest of the machine, never below 0', () => {
    const t = machineTable(agents, figures());
    expect(t.total).toMatchObject({ cpuPermille: 204, processes: 8 });
    expect(t.rest).toEqual({ cpuPermille: 206, memoryBytes: 14 * GB - t.total.memoryBytes });
    expect(machineTable(agents, figures({ cpuBusy: 100, memAvailable: 27 * GB })).rest).toEqual({ cpuPermille: 0, memoryBytes: 0 });
    expect(machineTable(agents, undefined).rest).toBeUndefined();
    expect(machineTable([], figures()).rows).toEqual([]);
  });
});

describe('withHistory', () => {
  it('starts with the reading itself, and adds a point only for a newer reading', () => {
    const a = withHistory(read({ cpuPermille: 5, atMs: 1 }), undefined)!;
    expect(a.history).toEqual([5]);
    const b = withHistory(read({ cpuPermille: 7, atMs: 2 }), a)!;
    expect(b.history).toEqual([5, 7]);
    expect(withHistory(read({ cpuPermille: 9, atMs: 2 }), b)!.history).toEqual([5, 7]);
    expect(withHistory(undefined, b)).toBeUndefined();
  });
});

describe('in the view', () => {
  const start = (v: ReturnType<typeof emptyView>) => applyEvent(v, 1, { producerId: 'n1', body: 'agentStarted', agentStarted: { agentId: 'agent-1', nodeId: 'n1', kind: 'claude-code', worktreeId: 'w' } } as never);
  let seq = 1;
  const say = (v: ReturnType<typeof emptyView>, over: object, producerId = 'n1') =>
    applyEvent(v, ++seq, { producerId, body: 'agentResources', agentResources: { agentId: 'agent-1', cpuPermille: 120, memoryBytes: 1000, memoryPeakBytes: 2000, processes: 3, atMs: 9, ...over } } as never);
  const resources = (v: ReturnType<typeof emptyView>) => tiles(v).find((a) => a.id.endsWith('agent-1'))?.resources;

  it('keeps the latest reading of a running agent from its own machine, and drops it at its end', () => {
    const v = emptyView();
    start(v);
    expect(resources(v)).toBeUndefined();
    say(v, {});
    expect(resources(v)).toMatchObject({ cpuPermille: 120, processes: 3, atMs: 9 });
    say(v, { cpuPermille: 300 });
    expect(resources(v)?.cpuPermille).toBe(300);
    say(v, {}, 'other-machine');
    expect(resources(v)?.cpuPermille).toBe(300);
    say(v, { processes: 0, memoryBytes: 0 });
    expect(resources(v)).toBeUndefined();
    say(v, {});
    applyEvent(v, ++seq, { producerId: 'n1', body: 'agentExited', agentExited: { agentId: 'agent-1', exitCode: 0 } } as never);
    expect(resources(v)).toBeUndefined();
  });

  it.each(['nodeOnline', 'agentInterrupted'] as const)('drops readings and history on %s', (body) => {
    const v = emptyView();
    start(v);
    say(v, {});
    expect(resources(v)?.history).toEqual([120]);
    const fields = body === 'nodeOnline' ? { nodeId: 'n1' } : { agentId: 'agent-1', kind: 'claude-code' };
    applyEvent(v, ++seq, { producerId: 'n1', body, [body]: fields } as never);
    expect(v.agents.get('n1/agent-1')?.resources).toBeUndefined();
    expect(resources(v)).toBeUndefined();
  });

  it('keeps the processor shares of the last readings, once per reading, bounded, and drops them with the agent', () => {
    const v = emptyView();
    start(v);
    const history = () => tiles(v).find((a) => a.id.endsWith('agent-1'))?.resources?.history;
    say(v, { cpuPermille: 10, atMs: 100 });
    expect(history()).toEqual([10]);
    say(v, { cpuPermille: 20, atMs: 200 });
    say(v, { cpuPermille: 20, atMs: 200 });
    say(v, { cpuPermille: 99, atMs: 150 });
    expect(history()).toEqual([10, 20]);
    for (let i = 0; i < HISTORY_MAX + 5; i++) say(v, { cpuPermille: 30, atMs: 300 + i });
    expect(history()).toHaveLength(HISTORY_MAX);
    applyEvent(v, ++seq, { producerId: 'n1', body: 'agentExited', agentExited: { agentId: 'agent-1', exitCode: 0 } } as never);
    expect(history()).toBeUndefined();
  });

  it('is read from a snapshot, for a running agent only', () => {
    const snap = (running: boolean) => fromSnapshot({ agents: [{ agentId: 'agent-1', nodeId: 'n1', kind: 'claude-code', worktreeId: 'w', running, resources: { agentId: 'agent-1', cpuPermille: 50, memoryBytes: 5000, processes: 2, outliving: 1, atMs: 4 } }] } as never);
    expect(resources(snap(true))).toMatchObject({ cpuPermille: 50, outliving: 1 });
    expect(resources(snap(false))).toBeUndefined();
  });
});
