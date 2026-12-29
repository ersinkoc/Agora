// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';

vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

import { PhoneDetails } from './Phone';
import { doingOf } from './PhoneScreen';
import { BoardEditContext } from '../components/boardContexts';
import { TeamContext, type TeamSource } from '../components/teamSource';
import { teamKey } from '../net/team';
import type { AgentTileModel } from '../model';
import type { BoardModel } from '../net/view';
import { preloadBoard } from '../shell/DeferredBoard';

// A project's pages come on their own (t-15604): in before the first draw, as once the window is idle.
beforeAll(preloadBoard);

let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  setLanguage('en');
  localStorage.clear();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.body.innerHTML = '';
  localStorage.clear();
  vi.unstubAllGlobals();
});

const boards: BoardModel[] = [
  {
    nodeId: 'hub',
    nodeName: 'Hub',
    projectId: 'github.com/other/project#1',
    project: 'other-repo',
    folders: [],
    tasks: [{
      id: 't0',
      taskId: 't0',
      title: 'Other task',
      status: 'open',
      owner: '',
      assignee: '',
      updatedMs: 1000,
    }],
  },
  {
    nodeId: 'hub',
    nodeName: 'Hub',
    projectId: 'github.com/org/repo#1',
    project: 'target-repo',
    folders: [],
    tasks: [{
      id: 't1',
      taskId: 't1',
      title: 'Target task',
      status: 'open',
      owner: '',
      assignee: '',
      updatedMs: 1000,
    }],
  },
] as unknown as BoardModel[];

it('selects remembered PhoneBoard when stored projectId differs by case or .git suffix', () => {
  localStorage.setItem('agora.shell.board.last', 'github.com/Org/Repo.git#1');
  act(() => root.render(
    <PhoneDetails
      tab="board"
      agents={[]}
      boards={boards}
      messages={[]}
      onBack={() => {}}
      onOpen={() => {}}
    />,
  ));
  expect(host.textContent).toContain('Target task');
});

it('offers Add task where the board can be written, which no second area offers on a phone', () => {
  const draw = (board: Partial<BoardModel>) => act(() => root.render(<BoardEditContext.Provider value={{ edit: async () => {} }}>
    <PhoneDetails tab="board" agents={[]} boards={[{ ...boards[0]!, ...board }]} messages={[]} onBack={() => {}} onOpen={() => {}} />
  </BoardEditContext.Provider>));
  const add = () => host.querySelector<HTMLButtonElement>('.phone__top button[aria-label="Add task"]') ?? undefined;
  draw({ shared: true });
  act(() => add()!.click());
  expect(document.querySelector('[data-board-task-dialog] form')).not.toBeNull();
  act(() => root.render(null));
  draw({ shared: false });
  expect(add()).toBeUndefined();
});

it('has the order, the grouping and the filters behind Show, which says how many are on', async () => {
  const task = (id: string, label: string) => ({ id, taskId: id, title: `Task ${id}`, status: 'open', owner: '', assignee: '', updatedMs: 1000, fields: { priority: 1, labels: [label] } });
  const board = { ...boards[1]!, tasks: [task('a', 'web'), task('b', 'node')] } as unknown as BoardModel;
  act(() => root.render(<PhoneDetails tab="board" agents={[]} boards={[board]} messages={[]} onBack={() => {}} onOpen={() => {}} />));
  const show = () => host.querySelector<HTMLButtonElement>('[data-phone-board-show]')!;
  const sheet = () => document.querySelector('[data-phone-board-sheet]');
  const pick = (name: string, value: string) => act(() => {
    const select = sheet()!.querySelector<HTMLSelectElement>(`select[aria-label="${name}"]`)!;
    select.value = value;
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  expect(show().getAttribute('aria-label')).toBe('Show');
  act(() => show().click());
  expect([...sheet()!.querySelectorAll('select')].map((s) => s.getAttribute('aria-label'))).toEqual(expect.arrayContaining([t('board-sort-label'), t('board-group-label'), t('board-task-filter-label'), t('board-task-filter-priority')]));
  pick(t('board-task-filter-label'), 'web');
  expect(show().getAttribute('aria-label')).toBe('Show, 1 filter on');
  expect(host.textContent).toContain('Task a');
  expect(host.textContent).not.toContain('Task b');
  act(() => [...sheet()!.querySelectorAll('button')].find((b) => b.textContent === t('board-filter-clear'))!.click());
  expect(host.textContent).toContain('Task b');
  act(() => document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
  expect(sheet()).toBeNull();
  await vi.waitFor(() => expect(document.activeElement).toBe(show()));
});

it('filters by the team role and the machine of who holds a task', () => {
  const held = (id: string, node: string) => ({ id, taskId: id, title: `Task ${id}`, status: 'claimed', ownerId: `${node}/a1`, owner: `${node} one`, assignee: '', machine: { id: node, name: node }, updatedMs: 1000 });
  const board = { ...boards[1]!, tasks: [held('a', 'desk'), held('b', 'lap')] } as unknown as BoardModel;
  const agents = ['desk', 'lap'].map((node) => ({ id: `${node}/a1`, machineId: node, firstRunId: `run-${node}` }));
  const team = { projectId: board.projectId, writer: '', version: '1', members: [{ identity: { node: 'desk', agent: 'a1', firstRun: 'run-desk' }, role: 'reviewer' }] };
  const source = { teams: new Map([[teamKey(board.projectId, undefined), team]]), agents, online: new Set(['desk', 'lap']), speaks: () => false } as unknown as TeamSource;
  act(() => root.render(<TeamContext.Provider value={source}>
    <PhoneDetails tab="board" agents={[]} boards={[board]} messages={[]} onBack={() => {}} onOpen={() => {}} />
  </TeamContext.Provider>));
  act(() => host.querySelector<HTMLButtonElement>('[data-phone-board-show]')!.click());
  const pick = (name: string, value: string) => act(() => {
    const select = document.querySelector<HTMLSelectElement>(`[data-phone-board-sheet] select[aria-label="${name}"]`)!;
    select.value = value;
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  pick(t('board-filter-role'), 'reviewer');
  expect(host.textContent).toContain('Task a');
  expect(host.textContent).not.toContain('Task b');
  pick(t('board-filter-role'), '');
  pick(t('board-filter-machine'), 'lap');
  expect(host.textContent).toContain('Task b');
  expect(host.textContent).not.toContain('Task a');
});

it('suppresses activity text in Phone doingOf when agent holds a claimed task on a board with differently-cased projectId', () => {
  const claimedBoards = [
    {
      projectId: 'github.com/acme/repo#root',
      project: 'repo',
      shared: true,
      tasks: [{ id: 't1', taskId: 't1', title: 'Fix bug', status: 'claimed', ownerId: 'n1/a1', owner: 'n1/a1', assignee: '' }],
    } as unknown as BoardModel,
  ];
  const claimedAgent = {
    id: 'n1/a1',
    name: 'a1',
    projectId: 'github.com/Acme/Repo#root',
    closed: false,
    activity: { toolKind: 1, tool: 'read', path: 'src/lib.rs', step: '', sinceMs: 0, cut: false },
  } as unknown as AgentTileModel;
  const idleAgent = { ...claimedAgent, id: 'n1/a2', name: 'a2' } as unknown as AgentTileModel;
  const fn = doingOf(claimedBoards);
  expect(fn(claimedAgent)).toBeUndefined();
  expect(fn(idleAgent)).toBeTruthy();
});
