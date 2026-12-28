// @vitest-environment jsdom
// t-5807: the Map's Team tab. The Machines / Team pair is in the Map's tools row where a board exists; Team draws the owner, the leader
// and a column per role with what each agent holds, dims a stopped agent, says "You" in the owner's window, and remembers its choice.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { teamKey, type TeamV } from '../net/team';
import type { BoardModel } from '../net/view';
import { FleetMap } from './FleetMap';
import { TeamContext, type TeamSource } from './teamSource';
import { preloadBoard } from '../shell/DeferredBoard';

// A project's pages come on their own (t-15604): in before the first draw, as once the window is idle.
beforeAll(preloadBoard);

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const hex = (n: number) => n.toString(16).padStart(32, '0');
const run = (n: number) => Uint8Array.from(hex(n).match(/../g)!.map((b) => parseInt(b, 16)));
const machines = [{ id: 'mac', name: 'mac', os: 'macos', online: true, agentsRunning: 2, lastSeenMs: 1 }];
const agent = (id: string, name: string, over: Partial<AgentTileModel> = {}): AgentTileModel => ({
  id: `mac/${id}`, name, accent: 'var(--agent-teal)', machine: 'mac', machineId: 'mac', workspace: 'w', state: 'working', preview: '', projectId: 'p1',
  firstRunId: hex(1), ...over,
});
const fleet = [
  agent('a1', 'lead one', { runId: run(11), model: 'opus 5.5', effort: 'high' }),
  agent('a2', 'dev one', { runId: run(12), state: 'idle' }),
  agent('a3', 'stopped one', { closed: true }),
];
const team: TeamV = { projectId: 'p1', writer: '', version: '1', members: [
  { identity: { node: 'mac', agent: 'a1', firstRun: hex(1) }, role: 'leader', boundRun: hex(11) },
  { identity: { node: 'mac', agent: 'a2', firstRun: hex(1) }, role: 'developer', boundRun: hex(12) },
] };
const board: BoardModel = { projectId: 'p1', project: 'auth', folders: [],
  tasks: [{ id: 'k1', taskId: 't-1', title: 'Fix login', status: 'claimed', owner: 'dev one', ownerId: 'mac/a2' }],
  leases: [{ path: 'src/a.rs', holder: 'dev one', holderId: 'mac/a2', expiresAtMs: 1 }, { path: 'src/b.rs', holder: 'dev one', holderId: 'mac/a2', expiresAtMs: 1 }] };
const source = (owner: boolean): TeamSource => ({ teams: new Map([[teamKey('p1', undefined), team]]), agents: fleet, online: new Set(['mac']), speaks: () => true,
  ...(owner ? { send: async () => {} } : {}) });

let root: Root;
let host: HTMLDivElement;
beforeEach(() => {
  localStorage.clear(); setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host);
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });

const show = (owner: boolean, boards: BoardModel[] = [board]) => act(() => root.render(
  <TeamContext.Provider value={source(owner)}><FleetMap machines={machines} fleet={fleet} messages={[]} boards={boards} onOpen={() => {}} /></TeamContext.Provider>));
const tab = (name: string) => [...host.querySelectorAll<HTMLElement>('[role="radio"], button')].find((b) => b.textContent === name);

describe("the Map's Team tab", () => {
  it('draws the owner, the leader and the role columns with what each holds, and remembers the choice', () => {
    show(true);
    expect(host.querySelector('.team-map')).toBeNull();
    act(() => tab('Team')!.click());
    expect(host.querySelector('.team-map__owner')?.textContent).toBe('You · owner');
    expect(host.querySelector('[data-team-leader] [data-team-node]')?.getAttribute('data-team-node')).toBe('mac/a1');
    expect(host.querySelector('[data-team-leader]')?.textContent).toContain('opus 5.5 · high');
    expect([...host.querySelectorAll('[data-team-column]')].map((c) => c.getAttribute('data-team-column'))).toEqual(['developer', 'none']);
    const dev = host.querySelector('[data-team-node="mac/a2"]')!;
    expect(dev.textContent).toContain('t-1');
    expect(dev.textContent).toContain('2 files held');
    expect(dev.querySelector('.team-card__task')?.getAttribute('title')).toBe('Fix login');
    expect(host.querySelector('[data-team-node="mac/a3"]')?.className).toContain('team-card--stopped');
    expect(localStorage.getItem('agora.map.tab')).toBe('team');
    // One card takes Tab; the rest are reached with the arrows.
    expect([...host.querySelectorAll('[data-team-focus]')].map((b) => b.getAttribute('tabindex'))).toEqual(['0', '-1', '-1']);
  });

  it('says Owner outside the owner\'s window, and offers no Team without a board', () => {
    localStorage.setItem('agora.map.tab', 'team');
    show(false);
    expect(host.querySelector('.team-map__owner')?.textContent).toBe('Owner');
    act(() => root.render(<TeamContext.Provider value={source(false)}><FleetMap machines={machines} fleet={fleet} messages={[]} onOpen={() => {}} /></TeamContext.Provider>));
    expect(host.querySelector('.team-map')).toBeNull();
    expect(tab('Team')).toBeUndefined();
  });

  it('filters to the agents that run, and the task chip opens the board', () => {
    show(true);
    act(() => tab('Team')!.click());
    act(() => host.querySelector<HTMLButtonElement>('[role="switch"]')!.click());
    expect(host.querySelector('[data-team-node="mac/a3"]')).toBeNull();
    act(() => host.querySelector<HTMLButtonElement>('.team-card__task')!.click());
    expect(document.querySelector('[role="dialog"]')).not.toBeNull();
  });
});
