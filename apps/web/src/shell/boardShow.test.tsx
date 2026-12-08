// @vitest-environment jsdom
// t-4304 (UI round 3, R3-11 part 2, slice B; the frame's notes-199 "Board"): the shown board's filters (agent, machine, labels…) are in
// the second area's Show group, folded at first, and the columns read them; the main bar keeps the search, the order and the grouping.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { demoAgents, demoApprovals, demoBoards, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { PLACES } from './places';
import { openBoardPage } from './boardProject';
import { setSharedBoardQuery } from '../components/boardQuery';
import { ALL_TASKS } from '../components/boardChores';
import type { PlaceProps } from './place';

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
  openBoardPage('demo-login', 'columns');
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

const props = (): PlaceProps => ({
  state: state(), sources: {}, actions: {} as HostActions, nav: { place: 'board', item: 'demo-login', go: vi.fn() },
  host: { workspace: () => null, panel: () => null, agentList: () => null },
});
const draw = () => act(() => root.render(<><aside><Second {...props()} /></aside><main><Main {...props()} /></main></>));
const toggle = () => host.querySelector<HTMLButtonElement>('aside [data-board-show-toggle]');
const cards = () => [...host.querySelectorAll('main [data-board-lanes] li.kit-card')].length;
const choose = (label: string, value: string) => act(() => {
  const select = host.querySelector<HTMLSelectElement>(`aside [data-board-show] select[aria-label="${label}"]`);
  if (!select) throw new Error(`no ${label}`);
  select.value = value;
  select.dispatchEvent(new Event('change', { bubbles: true }));
});

describe('the Board\'s filters are in the second area\'s Show group (R3-11)', () => {
  it('is folded at first, and the main bar has no agent or machine filter', () => {
    draw();
    expect(toggle()?.textContent).toContain(t('shell-board-show'));
    expect(toggle()?.getAttribute('aria-expanded')).toBe('false');
    expect(host.querySelector('aside [data-board-show]')).toBeNull();
    expect(host.querySelector(`main [role="group"][aria-label="${t('board-filter-agent')}"]`)).toBeNull();
    expect(host.querySelector('main [data-board-tools] input[type="search"]')).not.toBeNull();
  });

  it('opens, and a chosen agent filters the columns and is counted on the folded head', () => {
    draw();
    const all = cards();
    act(() => { toggle()?.click(); });
    expect(toggle()?.getAttribute('aria-expanded')).toBe('true');
    expect(localStorage.getItem('agora.shell.board.show')).toBe('open');
    const select = host.querySelector<HTMLSelectElement>(`aside [data-board-show] select[aria-label="${t('board-filter-agent')}"]`);
    expect(select?.options[0]?.textContent).toBe(t('shell-board-every-agent'));
    const agent = select?.options[1]?.value ?? '';
    choose(t('board-filter-agent'), agent);
    expect(cards()).toBeGreaterThan(0);
    expect(cards()).toBeLessThan(all);
    act(() => { toggle()?.click(); });
    expect(toggle()?.querySelector('.shell-group__count')?.textContent).toBe('1');
    act(() => { toggle()?.click(); });
    choose(t('board-filter-agent'), '');
    expect(cards()).toBe(all);
  });

  it('keeps the filter when Workspaces opens and the columns come back', () => {
    draw();
    act(() => { toggle()?.click(); });
    const select = host.querySelector<HTMLSelectElement>(`aside [data-board-show] select[aria-label="${t('board-filter-agent')}"]`);
    choose(t('board-filter-agent'), select?.options[1]?.value ?? '');
    const some = cards();
    act(() => { openBoardPage('demo-login', 'workspaces'); });
    act(() => { openBoardPage('demo-login', 'columns'); });
    expect(cards()).toBe(some);
  });
});
