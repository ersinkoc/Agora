// @vitest-environment jsdom
// t-4270 (UI round 3, R3-9, from mac/agent-67's gap audit item 4): Board opened on a list of the projects, which the second area already
// lists, and the columns came one click later. The frame (notes-199 "Board") opens on a project's columns. Now Board opens on the project
// last opened there, else the first one, and the crumb names it. All projects (every board, with the boards other people write) stays,
// as the second area's last row.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { demoAgents, demoApprovals, demoBoards, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { PLACES } from './places';
import { ALL_BOARDS } from './place';
import type { PlaceProps } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const state = (over: Partial<PanelState> = {}): PanelState => ({
  fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: demoApprovals, attention: [], changed: [], messages: [], boards: demoBoards,
  projects: [], now: 0, link: 'live', ...over,
});
const place = PLACES.find((p) => p.id === 'board');
if (!place?.Second) throw new Error('no Board place');
const { Main, Second } = place;

let host: HTMLElement;
let root: Root;
let went: (string | undefined)[];
beforeEach(() => {
  setLanguage('en');
  localStorage.clear();
  went = [];
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  localStorage.clear();
});

const props = (item?: string, over: Partial<PanelState> = {}): PlaceProps => ({
  state: state(over), sources: {}, actions: {} as HostActions, nav: { place: 'board', item, go: vi.fn((_p, id?: string) => { went.push(id); }) },
  host: { workspace: () => null, panel: () => null, agentList: () => null },
});
const draw = (p: PlaceProps) => act(() => root.render(<><aside><Second {...p} /></aside><main><Main {...p} /></main></>));
const title = () => host.querySelector('main .shell-main__title')?.textContent;
const rows = () => [...host.querySelectorAll<HTMLButtonElement>('aside .shell-list:not([data-board-project-rows]) button')];

describe('the Board place opens on a project\'s columns (R3-9)', () => {
  it('opens on the first project when none was opened before, and names it in the crumb', () => {
    draw(props());
    expect(title()).toBe('login-fix');
    expect(host.querySelector('main [data-project-overview]')).not.toBeNull();
    expect(went).toEqual(['demo-login']);
    expect(place.itemLabel?.(state(), 'demo-login')).toBe('login-fix');
  });

  it('opens on the project last opened there', () => {
    draw(props('demo-api-tests'));
    expect(title()).toBe('api-tests');
    act(() => root.unmount());
    root = createRoot(host);
    went = [];
    draw(props());
    expect(title()).toBe('api-tests');
    expect(went).toEqual(['demo-api-tests']);
  });

  it('falls back to the first project when the last one is gone', () => {
    draw(props('demo-api-tests'));
    act(() => root.unmount());
    root = createRoot(host);
    went = [];
    draw(props(undefined, { boards: demoBoards.filter((b) => b.projectId !== 'demo-api-tests') }));
    expect(title()).toBe('login-fix');
  });

  it('lists All projects first, then the projects with the one shown marked; All projects shows every board', () => {
    draw(props('demo-login'));
    const labels = rows().map((r) => r.textContent ?? '');
    expect(labels[0]).toContain(t('shell-all-projects'));
    expect(labels[1]).toContain('login-fix');
    expect(rows()[1]?.getAttribute('aria-current')).toBeTruthy();
    act(() => { rows()[0]?.click(); });
    expect(went.at(-1)).toBe(ALL_BOARDS);
    went = [];
    draw(props(ALL_BOARDS));
    expect(title()).toBe(t('shell-all-projects'));
    expect(went).toEqual([]);
    expect(rows()[0]?.getAttribute('aria-current')).toBeTruthy();
    expect(place.itemLabel?.(state(), ALL_BOARDS)).toBe(t('shell-all-projects'));
  });

  it('shows the calm empty board when there is no project', () => {
    draw(props(undefined, { boards: [] }));
    expect(title()).toBeUndefined();
    expect(went).toEqual([]);
  });
});
