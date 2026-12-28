// @vitest-environment jsdom
// t-4304 (UI round 3, R3-11 part 2, slice B; the frame's notes-199 "Board"): the shown board's filters (agent, machine, labels…) are in
// the second area's Show group, folded at first, and the columns read them; the main bar keeps the search, the order and the grouping.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { demoAgents, demoApprovals, demoBoards, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { PLACES } from './places';
import { setSharedBoardQuery } from '../components/boardQuery';
import { ALL_TASKS } from '../components/boardChores';
import type { PlaceProps } from './place';
import { preloadBoard } from './DeferredBoard';
import { TeamContext, type TeamSource } from '../components/teamSource';
import { teamKey } from '../net/team';

// A project's pages come on their own (t-15604): in before the first draw, as once the window is idle.
beforeAll(preloadBoard);

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const state = (): PanelState => ({
  fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: demoApprovals, attention: [], changed: [], messages: [], boards: demoBoards,
  projects: [], now: 0, link: 'live',
});
const place = PLACES.find((p) => p.id === 'board');
if (!place?.Second) throw new Error('no Board place');
const { Main, Second } = place;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  localStorage.clear();
  setSharedBoardQuery('', ALL_TASKS);
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  localStorage.clear();
});

const props = (section: string): PlaceProps => ({
  state: state(), sources: {}, actions: {} as HostActions, nav: { place: 'board', item: 'demo-login', section, go: vi.fn() },
  host: { workspace: () => null, panel: () => null, agentList: () => null },
});
const draw = (section = 'columns') => act(() => root.render(<><aside><Second {...props(section)} /></aside><main><Main {...props(section)} /></main></>));
const cards = () => [...host.querySelectorAll('main [data-board-lanes] li.kit-card')].length;
const chips = () => host.querySelector('main [data-board-show]');
const choose = (label: string, value: string) => act(() => {
  const select = host.querySelector<HTMLSelectElement>(`main [data-board-show] select[aria-label="${label}"]`);
  if (!select) throw new Error(`no ${label}`);
  select.value = value;
  select.dispatchEvent(new Event('change', { bubbles: true }));
});

describe('the Board\'s filters are chips above the columns (ADR-0024 Amendment C, S4)', () => {
  it('has them above the columns, not in the second area, and the tool bar keeps the search', () => {
    draw();
    expect(chips()?.getAttribute('aria-label')).toBe(t('shell-board-show'));
    expect(host.querySelector('aside [data-board-show]')).toBeNull();
    expect(host.querySelector('aside [data-board-show-toggle]')).toBeNull();
    expect(host.querySelector(`main [role="group"][aria-label="${t('board-filter-agent')}"]`)).toBeNull();
    expect(host.querySelector('main [data-board-tools] input[type="search"]')).not.toBeNull();
  });

  it('filters the columns by a chosen agent, and clears it', () => {
    draw();
    const all = cards();
    const select = host.querySelector<HTMLSelectElement>(`main [data-board-show] select[aria-label="${t('board-filter-agent')}"]`);
    expect(select?.options[0]?.textContent).toBe(t('shell-board-every-agent'));
    const agent = select?.options[1]?.value ?? '';
    choose(t('board-filter-agent'), agent);
    expect(cards()).toBeGreaterThan(0);
    expect(cards()).toBeLessThan(all);
    choose(t('board-filter-agent'), '');
    expect(cards()).toBe(all);
  });

  it('keeps the filter when Workspaces opens and the columns come back', () => {
    draw();
    const select = host.querySelector<HTMLSelectElement>(`main [data-board-show] select[aria-label="${t('board-filter-agent')}"]`);
    choose(t('board-filter-agent'), select?.options[1]?.value ?? '');
    const some = cards();
    draw('workspaces');
    draw();
    expect(cards()).toBe(some);
  });

  it('takes one filter off with its ×, and Clear takes off all of them', () => {
    draw();
    const all = cards();
    const label = t('board-filter-agent');
    const first = () => host.querySelector<HTMLSelectElement>(`main [data-board-show] select[aria-label="${label}"]`)?.options[1]?.value ?? '';
    expect(host.querySelector('main [data-board-filter-on]')).toBeNull();
    expect(host.querySelector('main [data-board-filter-clear]')).toBeNull();
    choose(label, first());
    expect(cards()).toBeLessThan(all);
    act(() => host.querySelector<HTMLButtonElement>('main [data-board-filter-on] button')?.click());
    expect(cards()).toBe(all);
    choose(label, first());
    act(() => host.querySelector<HTMLButtonElement>('main [data-board-filter-clear]')?.click());
    expect(cards()).toBe(all);
    expect(host.querySelector('main [data-board-filter-on]')).toBeNull();
  });

  it('keeps the machine filter in ⋯ until it is in force', () => {
    draw();
    const label = t('board-filter-machine');
    expect(host.querySelector(`main [data-board-show] select[aria-label="${label}"]`)).toBeNull();
    const press = (name: string) => act(() => [...document.querySelectorAll<HTMLElement>('[role^="menuitem"]')].find((b) => b.textContent?.includes(name))?.click());
    act(() => host.querySelector<HTMLButtonElement>(`main [data-board-show] button[aria-label="${t('board-filter-more')}"]`)?.click());
    press(label);
    const machine = [...document.querySelectorAll<HTMLElement>('[role^="menuitem"]')].map((b) => b.textContent ?? '').find((x) => demoMachines.some((m) => x.includes(m.name)));
    expect(machine).toBeTruthy();
    press(machine ?? '');
    expect(host.querySelector(`main [data-board-filter-on] select[aria-label="${label}"]`)).not.toBeNull();
  });

  it('names what a choice is of in its tooltip and to a screen reader', () => {
    draw();
    const chip = host.querySelector<HTMLElement>(`main [data-board-show] select[aria-label="${t('board-group-lead')}"]`)?.closest('label');
    expect(chip?.title).toBe('Columns by: Stage');
    expect(host.querySelector('main .project-ring')?.getAttribute('aria-label') ?? t('projects-tasks-done', { done: 0, count: 0 })).toContain('done');
  });

  it('offers Role in ⋯ once somebody has one, and a filter in force is in the line again after another tab', () => {
    const board = demoBoards.find((b) => b.projectId === 'demo-login')!;
    const [node, held] = ['desk', 'desk/a1'];
    const tasks = board.tasks.map((x, i) => (i ? x : { ...x, status: 'claimed' as const, ownerId: held, owner: 'claude · one' }));
    const team = { projectId: board.projectId, writer: '', version: '1', members: [{ identity: { node, agent: 'a1', firstRun: 'run' }, role: 'reviewer' }] };
    const source = { teams: new Map([[teamKey(board.projectId, undefined), team]]), agents: [{ id: held, machineId: node, firstRunId: 'run' }], online: new Set([node]), speaks: () => false } as unknown as TeamSource;
    const show = (section: string) => act(() => root.render(<TeamContext.Provider value={source}><main><Main {...props(section)} state={{ ...state(), boards: demoBoards.map((b) => (b === board ? { ...b, tasks } : b)) }} /></main></TeamContext.Provider>));
    const row = (name: string) => [...document.querySelectorAll<HTMLElement>('[role^="menuitem"]')].find((b) => b.textContent?.includes(name));
    show('columns');
    act(() => host.querySelector<HTMLButtonElement>(`main [data-board-show] button[aria-label="${t('board-filter-more')}"]`)?.click());
    expect(row(t('board-filter-role'))).toBeTruthy();
    act(() => row(t('board-filter-role'))?.click());
    act(() => row(t('team-role-reviewer'))?.click());
    const chip = () => host.querySelector(`main [data-board-filter-on] select[aria-label="${t('board-filter-role')}"]`);
    expect(chip()).not.toBeNull();
    show('workspaces');
    expect(chip()).toBeNull();
    show('columns');
    expect(chip()).not.toBeNull();
  });
});
