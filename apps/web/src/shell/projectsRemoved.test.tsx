// @vitest-environment jsdom
// t-5494: Board, Home and the Agents list's project picker follow the person's list (ADR-0157). A project removed from it has no row (its
// agents still show), each row offers the same ⋯ as the Agents list (Pin, Colour, Remove from list), pinned projects come first, and
// a removed project comes back with Undo, with Board's Removed group, or from its board while it is still the one shown.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { demoAgents, demoApprovals, demoBoards, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { pinProject, projectListSnapshot, removeProject, resetProjectList } from '../net/projectList';
import { setSharedBoardQuery } from '../components/boardQuery';
import { ALL_TASKS } from '../components/boardChores';
import { openBoardPage } from './boardProject';
import { PLACES } from './places';
import type { PlaceProps } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const state = (): PanelState => ({
  fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: demoApprovals, attention: [], changed: [], messages: [],
  boards: demoBoards.map((b) => ({ ...b, shared: true })), projects: [], now: 0, link: 'live',
});
const placeOf = (id: string) => {
  const p = PLACES.find((x) => x.id === id);
  if (!p?.Second) throw new Error(`no ${id} place`);
  return { Main: p.Main, Second: p.Second };
};

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  localStorage.clear();
  resetProjectList();
  openBoardPage('demo-login', 'columns');
  setSharedBoardQuery('', ALL_TASKS);
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  document.body.replaceChildren();
  localStorage.clear();
  resetProjectList();
});

const props = (place: string, item?: string): PlaceProps => ({
  state: state(), sources: {}, actions: {} as HostActions, nav: { place: place as PlaceProps['nav']['place'], item, go: vi.fn() },
  host: { workspace: () => null, panel: () => null, agentList: () => null },
});
const drawBoard = (item = 'demo-login') => {
  const { Main, Second } = placeOf('board');
  act(() => root.render(<><aside className="shell-side"><Second {...props('board', item)} /></aside><main>{Main && <Main {...props('board', item)} />}</main></>));
};
const drawHome = () => {
  const { Second } = placeOf('home');
  act(() => root.render(<aside className="shell-side"><Second {...props('home')} /></aside>));
};
const click = (el: Element | null | undefined) => act(() => { (el as HTMLElement | null)?.click(); });
const boardRows = () => [...host.querySelectorAll('aside [data-board-projects] [data-shell-project]')].map((r) => r.getAttribute('data-shell-project'));
const menuItem = (label: string) => [...document.querySelectorAll<HTMLElement>('[role=menu] [role=menuitem]')].find((b) => b.textContent?.trim() === label);

describe('Board follows the person\'s project list (t-5494)', () => {
  it('lists no removed project, leaves it out of All projects, and keeps it in a folded Removed group', () => {
    removeProject('demo-api-tests');
    drawBoard();
    expect(boardRows()).toEqual(['demo-login']);
    const all = [...host.querySelectorAll('aside [data-board-projects] .kit-row')].find((r) => r.textContent?.includes(t('shell-all-projects')));
    const login = demoBoards.find((b) => b.projectId === 'demo-login');
    expect(all?.textContent).toContain(t('shell-board-project-line', { count: login?.tasks.length ?? 0, doing: login?.tasks.filter((x) => x.status === 'claimed').length ?? 0 }));
    const toggle = host.querySelector<HTMLButtonElement>('aside [data-board-removed-toggle]');
    expect(toggle?.getAttribute('aria-expanded')).toBe('false');
    expect(toggle?.textContent).toContain(`${t('shell-board-removed')}1`);
    expect(host.querySelector('aside [data-board-removed]')).toBeNull();
  });

  it('has no Removed group while nothing is removed', () => {
    drawBoard();
    expect(boardRows()).toEqual(['demo-login', 'demo-api-tests']);
    expect(host.querySelector('[data-board-removed-toggle]')).toBeNull();
  });

  it('puts a removed project back from the Removed group, as a change newer than the mark', () => {
    removeProject('demo-api-tests', undefined, 100);
    drawBoard();
    click(host.querySelector('aside [data-board-removed-toggle]'));
    const back = host.querySelector<HTMLButtonElement>('aside [data-board-removed] button');
    expect(back?.textContent).toBe(t('project-put-back'));
    expect(back?.getAttribute('aria-label')).toBe(t('project-put-back-named', { name: 'api-tests' }));
    click(back);
    expect(boardRows()).toEqual(['demo-login', 'demo-api-tests']);
    expect(host.querySelector('[data-board-removed-toggle]')).toBeNull();
    const entry = projectListSnapshot().get('demo-api-tests');
    expect(entry?.removed).toBeUndefined();
    expect(entry?.at).toBeGreaterThan(100);
  });

  it('removes a project from its ⋯ after the question while an agent runs in it, then offers Undo', () => {
    drawBoard();
    click(host.querySelector('aside [data-shell-project="demo-api-tests"] button[aria-label="Actions for api-tests"]'));
    click(menuItem(t('project-remove')));
    expect(document.querySelector('[data-project-remove]')).not.toBeNull(); // codex · teal runs there
    click([...document.querySelectorAll<HTMLButtonElement>('[data-project-remove] button')].find((b) => b.textContent === t('project-remove')));
    expect(boardRows()).toEqual(['demo-login']);
    expect(host.querySelector('aside [data-project-removed]')?.textContent).toContain(t('project-removed', { name: 'api-tests' }));
    click([...host.querySelectorAll<HTMLButtonElement>('aside [data-project-removed] button')].find((b) => b.textContent === t('project-removed-undo')));
    expect(boardRows()).toEqual(['demo-login', 'demo-api-tests']);
  });

  it('puts pinned projects first', () => {
    pinProject('demo-api-tests', true, 'api-tests');
    drawBoard();
    expect(boardRows()).toEqual(['demo-api-tests', 'demo-login']);
    click(host.querySelector('aside [data-shell-project="demo-api-tests"] button[aria-label="Actions for api-tests"]'));
    expect(menuItem(t('project-unpin'))).toBeDefined();
  });

  it('keeps showing the board of a project removed while it was open, saying it is not in the list, with Put back', () => {
    removeProject('demo-api-tests');
    drawBoard('demo-api-tests');
    expect(host.querySelector('main .shell-main__title')?.textContent).toBe('api-tests');
    const line = host.querySelector('main [data-board-not-listed]');
    expect(line?.textContent).toContain(t('shell-board-not-listed'));
    expect(host.querySelector('aside [data-board-projects] [aria-current]')).toBeNull();
    click(line?.querySelector('button'));
    expect(host.querySelector('main [data-board-not-listed]')).toBeNull();
    expect(boardRows()).toContain('demo-api-tests');
  });
});

describe('Home\'s Projects follow the person\'s project list (t-5494)', () => {
  const homeRows = () => [...host.querySelectorAll('aside [data-shell-project]')].map((r) => r.getAttribute('data-shell-project'));

  it('lists no removed project and puts pinned ones first, each with the project ⋯', () => {
    drawHome();
    const before = homeRows();
    expect(before).toContain('demo-api-tests');
    expect(host.querySelector('aside [data-shell-project="demo-login"] button[aria-label="Actions for login-fix"]')).not.toBeNull();
    act(() => { removeProject('demo-api-tests'); });
    expect(homeRows()).not.toContain('demo-api-tests');
    act(() => { pinProject('demo-ui', true, 'ui-polish'); });
    expect(homeRows()[0]).toBe('demo-ui');
  });

  it('groups quiet boards (no running agent, no open card, no online workspace) under collapsed Quiet projects with Remove', () => {
    const { Second } = placeOf('board');
    const quietBoard = { projectId: 'demo-quiet', project: 'quiet-repo', folders: [{ nodeId: 'offline-node', machine: 'off', path: '/q' }], tasks: [], leases: [] };
    const s = { ...state(), boards: [...state().boards, quietBoard] };
    act(() => root.render(<aside className="shell-side"><Second {...{ ...props('board', 'demo-login'), state: s }} /></aside>));
    expect(boardRows()).not.toContain('demo-quiet');
    const toggle = host.querySelector<HTMLButtonElement>('aside [data-board-quiet-toggle]');
    expect(toggle?.getAttribute('aria-expanded')).toBe('false');
    expect(toggle?.textContent).toContain(`${t('shell-board-quiet')}1`);
    click(toggle);
    expect(host.querySelector('aside [data-board-quiet] [data-shell-project="demo-quiet"]')).not.toBeNull();
  });

  it('keeps a removed project board open in BoardMain when nav.item differs by case or .git suffix', () => {
    const { Main } = placeOf('board');
    const s = {
      ...state(),
      boards: [
        { nodeId: 'hub', nodeName: 'Hub', projectId: 'github.com/other/project#1', project: 'other-repo', shared: true, folders: [], tasks: [] },
        { nodeId: 'hub', nodeName: 'Hub', projectId: 'github.com/org/repo#1', project: 'my-repo', shared: true, folders: [], tasks: [] },
      ] as unknown as PanelState['boards'],
    };
    act(() => { removeProject('github.com/org/repo#1'); });
    act(() => root.render(<main><Main {...{ ...props('board', 'github.com/Org/Repo.git#1'), state: s }} /></main>));
    expect(host.querySelector('h2.shell-main__title')?.textContent).toBe('my-repo');
  });
});
