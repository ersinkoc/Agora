// @vitest-environment jsdom
// t-4357 (UI round 4, R4-1, the frame's notes-199 "Board"): the second area is the board's frame. Its head holds the one primary
// action, Add task; each project row says "N tasks · M doing"; Show holds the order and the grouping beside the filters, so the main
// bar keeps only the search. The main area names the project with its task count, and a card shows its whole title up to the cut.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { demoAgents, demoApprovals, demoBoards, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { BoardModel, MachineModel } from '../net/view';
import type { BoardEditApi } from '../net/boardEdit';
import { BoardNoticeContext, BoardRecoverContext } from '../components/BoardRecover';
import { BoardEditContext } from '../components/BoardTaskDetails';
import { TITLE_MAX, plain } from '../components/boardColumns';
import { PLACES } from './places';
import { openBoardPage } from './boardProject';
import { setSharedBoardQuery } from '../components/boardQuery';
import { ALL_TASKS } from '../components/boardChores';
import type { PlaceProps } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const LONG = 'Keep the session cookie across a restart of the node, the hub and the browser tab '.repeat(3).trim();
const boards = (): BoardModel[] => demoBoards.map((b) => ({
  ...b, shared: true,
  tasks: b.projectId === 'demo-login' ? b.tasks.map((x, i) => (i === 0 ? { ...x, title: LONG } : x)) : b.tasks,
}));
const state = (): PanelState => ({
  fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: demoApprovals, attention: [], changed: [], messages: [], boards: boards(),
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
const editing: BoardEditApi = { edit: vi.fn(async () => {}) };
const draw = (api: BoardEditApi = editing) => act(() => root.render(<BoardEditContext.Provider value={api}>
  <aside><Second {...props()} /></aside><main><Main {...props()} /></main>
</BoardEditContext.Provider>));
const openShow = () => act(() => { host.querySelector<HTMLButtonElement>('aside [data-board-show-toggle]')?.click(); });
const select = (label: string) => host.querySelector<HTMLSelectElement>(`aside [data-board-show] select[aria-label="${label}"]`);
const login = () => boards().find((b) => b.projectId === 'demo-login');

describe('the Board\'s second area is its frame (R4-1)', () => {
  it('shows the shared board notice once, clears it on a project change and skips machine boards', async () => {
    const unreadable = vi.fn(async (id: string) => id === 'demo-login');
    const api = { unreadable };
    const show = async (id: string, writer?: BoardModel['writer']) => {
      const p = props();
      const board = { ...login()!, projectId: id, writer, tasks: [], shared: false };
      await act(async () => root.render(<BoardNoticeContext.Provider value={api}>
        <Main {...p} state={{ ...p.state, boards: [board] }} nav={{ ...p.nav, item: id }} />
      </BoardNoticeContext.Provider>));
    };
    // A refused board can look unshared when only one of its machines is online.
    await show('demo-login');
    await show('demo-login');
    expect(host.querySelector('[data-board-unreadable]')?.textContent).toContain('The owner can recover it.');
    expect(host.querySelector('[data-board-recover]')).toBeNull();
    await show('another');
    expect(host.querySelector('[data-board-unreadable]')).toBeNull();
    await show('local', { id: 'desk', name: 'Desk' });
    expect(unreadable.mock.calls).toEqual([['demo-login'], ['another']]);
  });

  it('shows the owner recovery actions above the selected project’s tasks', async () => {
    const status = vi.fn(async (id: string) => id === 'demo-login' ? { totalBytes: 3, sha256: 'a'.repeat(64) } : undefined);
    const api = { status, download: vi.fn(), reset: vi.fn() };
    await act(async () => root.render(<BoardRecoverContext.Provider value={api}>
      <Main {...props()} />
    </BoardRecoverContext.Provider>));
    expect(status).toHaveBeenCalledTimes(1);
    expect(status).toHaveBeenCalledWith('demo-login');
    expect(host.querySelector('[data-board-recover] button')).not.toBeNull();
    expect(host.querySelector('[data-board-unreadable]')).toBeNull();
    const p = props();
    const other = { ...login()!, projectId: 'other', tasks: [] };
    await act(async () => root.render(<BoardRecoverContext.Provider value={api}>
      <Main {...p} state={{ ...p.state, boards: [other] }} nav={{ ...p.nav, item: 'other' }} />
    </BoardRecoverContext.Provider>));
    expect(status).toHaveBeenLastCalledWith('other');
    expect(host.querySelector('[data-board-recover]')).toBeNull();
  });

  it('puts Add task in the side head, the one primary action, and none in the main bar', () => {
    draw();
    const add = host.querySelector<HTMLButtonElement>('aside [data-board-add-task]');
    expect(add?.textContent).toBe(t('board-task-add'));
    expect([...host.querySelectorAll('main button')].some((b) => b.textContent === t('board-task-add'))).toBe(false);
  });

  it('opens the new-task dialog over the columns from the side head', () => {
    draw();
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    act(() => { host.querySelector<HTMLButtonElement>('aside [data-board-add-task]')?.click(); });
    expect(document.querySelector('[role="dialog"]')).not.toBeNull();
  });

  it('has no Add task where the board cannot be edited', () => {
    draw({});
    expect(host.querySelector('aside [data-board-add-task]')).toBeNull();
  });

  it('says under each project row how many tasks it has and how many are being done', () => {
    draw();
    const rows = [...host.querySelectorAll('aside [data-board-projects] button')];
    const b = login();
    const line = t('shell-board-project-line', { count: b?.tasks.length ?? 0, doing: b?.tasks.filter((x) => x.status === 'claimed').length ?? 0 });
    expect(rows.find((r) => r.textContent?.includes('login-fix'))?.textContent).toContain(line);
    expect(host.querySelector('aside [data-board-projects]')?.previousElementSibling?.textContent).toBe(t('shell-group-projects'));
  });

  it('names the project in the main area with its task count', () => {
    draw();
    expect(host.querySelector('main [data-board-task-count]')?.textContent).toBe(t('projects-task-count', { count: login()?.tasks.length ?? 0 }));
  });

  it('keeps only the search in the main bar; the order and the grouping are in Show, and they change the columns', () => {
    draw();
    expect(host.querySelector(`main [role="radiogroup"][aria-label="${t('board-sort-label')}"]`)).toBeNull();
    expect(host.querySelector(`main [role="radiogroup"][aria-label="${t('board-group-label')}"]`)).toBeNull();
    expect(host.querySelector('main [data-board-tools] input[type="search"]')).not.toBeNull();
    openShow();
    expect(select(t('board-sort-label'))).not.toBeNull();
    const group = select(t('board-group-label'));
    expect([...(group?.options ?? [])].map((o) => o.value)).toContain('agent');
    const columns = host.querySelectorAll('main [data-board-lanes] section[data-column]').length;
    act(() => {
      if (!group) throw new Error('no Group');
      group.value = 'agent';
      group.dispatchEvent(new Event('change', { bubbles: true }));
    });
    expect(host.querySelectorAll('main [data-board-lanes] section[data-column]').length).not.toBe(columns);
  });

  it('shows a card\'s whole title up to the cut, never two clamped lines', () => {
    draw();
    const title = [...host.querySelectorAll<HTMLButtonElement>('main [data-task-select]')].find((b) => b.title === LONG);
    expect(title?.textContent).toBe(plain(LONG, TITLE_MAX));
    expect(title?.className).not.toContain('line-clamp');
  });
});
