// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import type { AgentTileModel } from '../model';
import { runHex, teamKey, type TeamV } from '../net/team';
import { ContextMenuHost } from '../layout/ContextMenu';
import type { BoardEditApi } from '../net/boardEdit';
import { ALL_TASKS, choreTasks, filterChoices, filtering, lanesOf, matches, roleChoices, unfiltered, withRoles } from './boardChores';
import { COLUMN_PAGE } from './boardColumns';
import { BoardEditContext } from './boardContexts';
import { TeamContext, type TeamSource } from './teamSource';
import { BoardColumns } from './BoardBody';
import { laneName } from './BoardLanes';
import { saveLanePrefs } from './boardColumnPrefs';
import { BoardTaskNavigation } from './boardTaskNavigation';

// ADR-0096 decision 6: the board's own chores (filter, sort, group), plain code over the board's data in this window; nothing is sent.
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const task = (id: string, title: string, status: BoardTaskModel['status'] = 'open', owner = ''): BoardTaskModel => ({ id: `p/${id}`, taskId: id, title, status, owner });
const tasks = [
  task('1', 'Write the release notes'),
  task('2', 'Port the parser', 'claimed', 'codex · teal'),
  task('3', 'écrire la doc', 'done', 'claude · amber'),
  task('4', 'Fix task 10', 'claimed', 'claude · amber'),
  task('5', 'Fix task 9'),
];

describe('the chores', () => {
  it('filters on every word, in the title or the agent that holds it, any case and accent; hidden characters do not hide a match', () => {
    expect(choreTasks(tasks, { ...ALL_TASKS, text: 'FIX' }).map((t) => t.taskId)).toEqual(['4', '5']);
    expect(choreTasks(tasks, { ...ALL_TASKS, text: 'amber fix' }).map((t) => t.taskId)).toEqual(['4']);
    expect(choreTasks(tasks, { ...ALL_TASKS, text: 'ecrire' }).map((t) => t.taskId)).toEqual(['3']);
    expect(matches(task('9', 'Re‮lease'), 'release')).toBe(true);
    expect(choreTasks(tasks, { ...ALL_TASKS, text: '   ' })).toHaveLength(5);
    // A subtask is found by its parent task's title too.
    expect(matches({ ...task('7', 'Tests'), parent: { title: 'Port the parser' } }, 'parser')).toBe(true);
  });
  it('sorts as added, newest first or by title (numbers in order), never changing the board', () => {
    const copy = [...tasks];
    expect(choreTasks(tasks, { ...ALL_TASKS, sort: 'newest' }).map((t) => t.taskId)).toEqual(['5', '4', '3', '2', '1']);
    expect(choreTasks(tasks, { ...ALL_TASKS, sort: 'title' }).map((t) => t.taskId)).toEqual(['3', '5', '4', '2', '1']);
    expect(tasks).toEqual(copy);
  });
  it('groups by column (four, always: Blocked too, ADR-0163) or by agent (nobody first, then each agent by name)', () => {
    expect(lanesOf(tasks, ALL_TASKS).map((l) => [l.id, l.total])).toEqual([['col:backlog', 2], ['col:doing', 2], ['col:blocked', 0], ['col:done', 1]]);
    // ADR-0125: a board that reviews tasks has its Review column, and keeps it while a filter hides every task in review.
    expect(lanesOf(tasks, ALL_TASKS, {}, true).map((l) => l.id)).toEqual(['col:backlog', 'col:doing', 'col:review', 'col:blocked', 'col:done']);
    // ADR-0163: To do where the hub keeps the stage.
    expect(lanesOf(tasks, ALL_TASKS, {}, true, undefined, true).map((l) => l.id))
      .toEqual(['col:backlog', 'col:todo', 'col:doing', 'col:review', 'col:blocked', 'col:done']);
    const reviewed = [...tasks, task('6', 'Check the build', 'review', 'codex · teal')];
    expect(lanesOf(reviewed, { ...ALL_TASKS, text: 'parser' }).map((l) => [l.id, l.total]))
      .toEqual([['col:backlog', 0], ['col:doing', 1], ['col:review', 0], ['col:blocked', 0], ['col:done', 0]]);
    // By agent, a task in review stays with the agent that holds it.
    expect(lanesOf(reviewed, { ...ALL_TASKS, group: 'agent' }).find((l) => l.by === 'agent' && l.agent === 'codex · teal')!.cards.map((c) => c.taskId))
      .toEqual(['2', '6']);
    const byAgent = lanesOf(tasks, { ...ALL_TASKS, group: 'agent' });
    expect(byAgent.map((l) => [l.by === 'agent' ? l.agent : '', l.cards.map((c) => c.taskId)])).toEqual([['', ['1', '5']], ['claude · amber', ['3', '4']], ['codex · teal', ['2']]]);
  });
  it('filters and groups by stable identities when names are duplicated', () => {
    const sameName = ['west', 'east'].map(id => ({
      ...task(id, `Task ${id}`, 'claimed', 'Ada'),
      ownerId: `${id}/ada`, machine: { id, name: 'Shop' },
    }));
    expect(filterChoices(sameName, ALL_TASKS, 'machine').map(item => item.id)).toEqual(['east', 'west']);
    expect(choreTasks(sameName, { ...ALL_TASKS, text: 'shop', agent: 'west/ada', machine: 'west' })).toEqual([sameName[0]]);
    expect(lanesOf(sameName, { ...ALL_TASKS, group: 'agent' }).map(lane => lane.id)).toEqual(['agent:east/ada', 'agent:west/ada']);
    expect(lanesOf(sameName, { ...ALL_TASKS, group: 'machine' }).map(lane => lane.id)).toEqual(['machine:east', 'machine:west']);
  });
  it('pages a long lane as the columns do, after the filter', () => {
    const many = Array.from({ length: COLUMN_PAGE + 30 }, (_, i) => task(`${i}`, i % 2 ? `odd ${i}` : `even ${i}`));
    const [backlog] = lanesOf(many, ALL_TASKS);
    expect([backlog!.total, backlog!.cards.length]).toEqual([COLUMN_PAGE + 30, COLUMN_PAGE]);
    expect(lanesOf(many, ALL_TASKS, { 'col:backlog': COLUMN_PAGE + 30 })[0]!.cards).toHaveLength(COLUMN_PAGE + 30);
    const [revealed] = lanesOf(many, ALL_TASKS, {}, false, many.at(-1)!.id);
    expect(revealed!.cards).toHaveLength(COLUMN_PAGE + 1);
    expect(revealed!.cards.at(-1)).toBe(many.at(-1));
    expect(lanesOf(many, { ...ALL_TASKS, text: 'odd' })[0]!.total).toBe((COLUMN_PAGE + 30) / 2);
  });
});

let host: HTMLElement;
let root: Root;
// Done starts folded (t-16326); these tests count the cards of every column.
beforeEach(() => { setLanguage('en'); for (const key of ['hub:p', 'hub:q']) saveLanePrefs(key, { 'col:done': { fold: false } }); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

describe('ADR-0155 roles on the Board', () => {
  const held = (id: string, ownerId: string, status: BoardTaskModel['status'] = 'claimed') => ({ ...task(id, `Task ${id}`, status, ownerId), ownerId });
  const roled = withRoles([held('1', 'm1/lead'), held('2', 'm1/dev'), held('3', 'm2/dev2', 'done'), task('4', 'Open one'), held('5', 'm1/plain')],
    new Map([['m1/lead', 'leader'], ['m1/dev', 'developer'], ['m2/dev2', 'developer']] as const));

  it('gives each card its holder\'s role, and keeps the very array when nobody has one', () => {
    expect(roled.map((c) => c.ownerRole)).toEqual(['leader', 'developer', 'developer', undefined, undefined]);
    expect(withRoles(tasks, new Map())).toBe(tasks);
  });

  it('filters by role, offers only the roles the other filters keep, and clears it with the rest', () => {
    const q = { ...ALL_TASKS, role: 'developer' as const };
    expect(choreTasks(roled, q).map((c) => c.taskId)).toEqual(['2', '3']);
    expect(roleChoices(roled, ALL_TASKS)).toEqual(['leader', 'developer']);
    // The chosen role stays offered even when the text leaves none of its cards.
    expect(roleChoices(roled, { ...q, text: 'lead' })).toEqual(['leader', 'developer']);
    expect(roleChoices(roled, { ...ALL_TASKS, text: 'lead' })).toEqual(['leader']);
    expect(filtering(q)).toBe(true);
    expect(filtering(unfiltered({ ...q, text: 'x', label: 'y', priority: 2, group: 'agent' }))).toBe(false);
    expect(unfiltered(q).group).toBe('column');
  });
});

describe('the board\'s tools', () => {
  const board: BoardModel = { projectId: 'p', project: 'shop', folders: [], tasks, leases: [] };
  const typeInto = (el: HTMLInputElement, value: string) => act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(el, value);
    el.dispatchEvent(new Event('input', { bubbles: true }));
  });
  const radio = (group: string, name: string) => [...host.querySelectorAll(`[role=radiogroup][aria-label="${group}"] [role=radio]`)].find((r) => r.textContent === name) as HTMLElement;
  const cards = () => [...host.querySelectorAll('[data-task-id]')].map((c) => c.getAttribute('data-task-id'));

  it('shortens the hint for a narrow field without losing the full filter instructions', () => {
    let resize!: (width: number) => void;
    vi.stubGlobal('ResizeObserver', class {
      constructor(private callback: (entries: { contentRect: { width: number } }[]) => void) {}
      observe(el: Element) {
        if (el.matches('input[type=search]')) resize = (width) => this.callback([{ contentRect: { width } }]);
      }
      disconnect() {}
    });
    try {
      act(() => root.render(<BoardColumns board={board} />));
      const input = host.querySelector('input[type=search]') as HTMLInputElement;
      const hint = t('board-filter-placeholder');
      act(() => resize(324));
      expect(input.placeholder).toBe('Filter tasks');
      expect(input.getAttribute('aria-description')).toBe(hint);
      expect(input.title).toBe(hint);
      typeInto(input, 'fix');
      act(() => resize(560));
      expect(input.placeholder).toBe(hint);
      expect(input.getAttribute('aria-label')).toBe('Filter tasks');
      expect(input.value).toBe('fix');
    } finally { vi.unstubAllGlobals(); }
  });

  it('filters, says how many match, and clears from the empty state', () => {
    act(() => root.render(<BoardColumns board={board} />));
    const input = host.querySelector('input[type=search]') as HTMLInputElement;
    expect(input.getAttribute('aria-label')).toBe('Filter tasks');
    typeInto(input, 'fix');
    expect(cards()).toEqual(['p/5', 'p/4']); // Backlog, then Doing
    expect(host.querySelector('[data-board-tools] [role=status]')?.textContent).toBe('2 of 5 tasks');
    typeInto(input, 'nothing like this');
    expect(host.textContent).toContain('No task matches');
    act(() => { [...host.querySelectorAll('button')].find((b) => b.textContent === 'Clear the filter')!.click(); });
    expect(cards()).toHaveLength(5);
  });

  it('keeps what an unseen agent holds apart from what nobody holds, and offers no nameless filter', () => {
    const tasks = [
      { id: 'a', title: 'Free', status: 'open', owner: '' },
      { id: 'b', title: 'Held out of sight', status: 'claimed', owner: '', ownerHidden: true },
      { id: 'c', title: 'Done out of sight', status: 'done', owner: '', ownerHidden: true },
      { id: 'd', title: 'Done by a person', status: 'done', owner: '' },
    ] as BoardTaskModel[];
    const lanes = lanesOf(tasks, { ...ALL_TASKS, group: 'agent' });
    expect(lanes.map((l) => [l.id, laneName(l), l.cards.map((c) => c.id)])).toEqual([
      ['agent:', 'Unassigned', ['a', 'd']], ['agent-unseen', 'An agent you cannot see', ['b', 'c']]]);
    expect(lanesOf(tasks, { ...ALL_TASKS, group: 'machine' }).map((l) => [l.id, laneName(l), l.cards.map((c) => c.id)])).toEqual([
      ['machine:', 'No machine yet', ['a', 'd']], ['machine-unseen', 'A machine you cannot see', ['b', 'c']]]);
    expect(filterChoices(tasks, ALL_TASKS, 'agent')).toEqual([]);
  });

  it('groups by agent with a lane per agent, each card saying its column', () => {
    act(() => root.render(<BoardColumns board={board} />));
    act(() => radio('Group', 'Agent').click());
    const lanes = [...host.querySelectorAll('[data-lane]')].map((l) => l.getAttribute('data-lane'));
    expect(lanes).toEqual(['-', 'claude · amber', 'codex · teal']);
    expect(host.querySelector('[data-lane="-"] h3')?.textContent).toContain('Unassigned');
    expect(host.querySelector('[data-lane="claude · amber"] [data-task-id="p/3"]')?.textContent).toContain('Done');
    act(() => radio('Sort', 'Newest').click());
    expect(cards()[0]).toBe('p/5');
  });

  it('shows each holder\'s team role on its card and filters by it, from the board\'s own team only', () => {
    const run = (byte: number) => new Uint8Array(16).fill(byte);
    const team: TeamV = { projectId: 'p', writer: '', version: '4', members: [
      { identity: { node: 'm1', agent: 'a1', firstRun: runHex(run(1))! }, role: 'leader', boundRun: runHex(run(11)) },
      { identity: { node: 'm1', agent: 'a2', firstRun: runHex(run(2))! }, role: 'reviewer' },
    ] };
    const agent = (id: string, first: number, live: number): AgentTileModel => ({ id: `m1/${id}`, name: id, accent: '', machine: 'm1', machineId: 'm1', workspace: '', state: 'idle', preview: '',
      firstRunId: runHex(run(first)), runId: run(live) });
    const source: TeamSource = { teams: new Map([[teamKey('p', ''), team]]), agents: [agent('a1', 1, 11), agent('a2', 2, 12), agent('a3', 3, 13)], online: new Set(['m1']), speaks: () => true };
    const held = (id: string, ownerId: string) => ({ ...task(id, `Task ${id}`, 'claimed', ownerId), ownerId });
    const roleBoard: BoardModel = { ...board, tasks: [held('1', 'm1/a1'), held('2', 'm1/a2'), held('3', 'm1/a3'), task('4', 'Open')] };
    act(() => root.render(<TeamContext.Provider value={source}><BoardColumns board={roleBoard} /></TeamContext.Provider>));
    const badge = (id: string) => { const b = host.querySelector(`[data-task-id="p/${id}"] [data-team-role-badge]`); return b && `${b.getAttribute('data-team-role-badge')} ${b.getAttribute('title')}`; };
    // t-5806: the reviewer's run is not the one the team bound (it has none), so its chip is the dimmed one. It does run, under another run than
    // its first: "Restarted", never "Not running" (t-17060).
    expect([badge('1'), badge('2'), badge('3'), badge('4')]).toEqual(['leader Leader', 'reviewer Reviewer: Restarted', null, null]);
    expect([...host.querySelectorAll('[data-board-role]')].map((b) => b.textContent)).toEqual(['Leader', 'Reviewer']);
    act(() => (host.querySelector('[data-board-role="reviewer"]') as HTMLElement).click());
    expect(cards()).toEqual(['p/2']);
    expect(host.querySelector('[data-board-tools] [role=status]')?.textContent).toBe('1 of 4 tasks');
    act(() => (host.querySelector('[data-board-role="reviewer"]') as HTMLElement).click());
    expect(cards()).toHaveLength(4);
    // A local board of machine m1 has its own team: the shared board's roles are not its.
    act(() => root.render(<TeamContext.Provider value={source}><BoardColumns board={{ ...roleBoard, writer: { id: 'm1', name: 'm1' } }} /></TeamContext.Provider>));
    expect(host.querySelector('[data-team-role-badge], [data-board-role]')).toBeNull();
  });

  it('a task in review says its column when grouped by agent, and another board starts unfiltered', () => {
    const reviewed: BoardModel = { ...board, reviewEnabled: true, tasks: [...tasks, task('6', 'Check the build', 'review', 'codex · teal')] };
    act(() => root.render(<BoardColumns board={reviewed} />));
    expect([...host.querySelectorAll('[data-column]')].map((c) => c.getAttribute('data-column'))).toEqual(['backlog', 'doing', 'review', 'blocked', 'done']);
    act(() => radio('Group', 'Agent').click());
    expect(host.querySelector('[data-lane="codex · teal"] [data-task-id="p/6"]')?.textContent).toContain('Review');
    typeInto(host.querySelector('input[type=search]') as HTMLInputElement, 'build');
    act(() => root.render(<BoardColumns board={{ ...board, projectId: 'q' }} />));
    expect((host.querySelector('input[type=search]') as HTMLInputElement).value).toBe('');
    expect(host.querySelector('[data-lane]')).toBeNull();
    expect(cards()).toHaveLength(5);
  });
});

it('omits Machine grouping when all board folders and tasks are on one machine', () => {
  const west = { id: 'west', name: 'West' };
  const folders = ['/one', '/two'].map(path => ({ nodeId: west.id, machine: west.name, path }));
  const located = { ...tasks[1]!, machine: west };
  act(() => root.render(<BoardColumns board={{
    projectId: 'p', project: 'shop', machineIds: ['west', 'east'], folders, tasks: [located], leases: [],
  }} />));
  expect(host.querySelector('[role=radiogroup][aria-label=Group] [title=Machine]')).toBeNull();
});

it('combines quick chips with text and offers Machine grouping for a multi-machine project', () => {
  const located = [
    { ...tasks[1]!, ownerId: 'west/one', machine: { id: 'west', name: 'West <b>' } },
    { ...tasks[2]!, owner: 'East agent', ownerId: 'east/two', machine: { id: 'east', name: 'East' } },
    { ...tasks[3]!, ownerId: 'west/three', machine: { id: 'west', name: 'West <b>' } },
  ];
  act(() => root.render(<BoardColumns board={{ projectId: 'p', project: 'shop', folders: [], tasks: located, leases: [] }} />));
  const chip = host.querySelector<HTMLButtonElement>('[role=group][aria-label=Machines] [title="West <b>"]')!;
  expect(chip.querySelector('b')).toBeNull();
  act(() => chip.click());
  expect(chip.getAttribute('aria-pressed')).toBe('true');
  act(() => [...host.querySelectorAll<HTMLButtonElement>('[role=group][aria-label=Agents] button')].find(button => button.textContent === 'claude · amber')!.click());
  act(() => host.querySelector<HTMLButtonElement>('[role=radiogroup][aria-label=Group] [title=Machine]')!.click());
  expect(host.querySelector('[data-lane=west] [data-task-id="p/4"]')?.textContent).toContain('Doing');
  expect(host.querySelector('[data-lane=east]')).toBeNull();
});

it('selects and focuses a hidden parent, and lets keyboard activation enter its actions', () => {
  const parent = { ...tasks[1]!, context: { agentId: 'west/one', online: true, conversation: false, branch: '', path: '/repo' } };
  const child = { ...tasks[0]!, title: 'Child', parent: { id: parent.id, title: parent.title } };
  const data = { projectId: 'p', project: 'shop', folders: [], tasks: [child, parent], leases: [] };
  let opens = 0;
  act(() => root.render(<BoardTaskNavigation.Provider value={{ files: () => { opens++; return true; } }}><BoardColumns board={data} /></BoardTaskNavigation.Provider>));
  const input = host.querySelector<HTMLInputElement>('input[type=search]')!;
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, 'Child');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  expect(host.querySelector('[data-task-id="p/2"]')).toBeNull();
  act(() => host.querySelector<HTMLButtonElement>('button[aria-label="Parent task: Port the parser"]')!.click());
  const title = host.querySelector<HTMLButtonElement>('[data-task-select="p/2"]')!;
  expect(title.getAttribute('aria-pressed')).toBe('true');
  expect(document.activeElement).toBe(title);
  act(() => title.click());
  // A card with no action of its own: the keyboard goes to its ⋯, where Files is (t-16326).
  const more = host.querySelector<HTMLButtonElement>('[data-task-id="p/2"] [aria-haspopup=menu]')!;
  expect(document.activeElement).toBe(more);
  act(() => more.click());
  expect(opens).toBe(0);
  act(() => [...document.querySelectorAll<HTMLElement>('[role=menuitem]')].find((b) => b.textContent === 'Files')!.click());
  expect(opens).toBe(1);
});

it('drops stale moveStatus and clears placePending when switching boards', async () => {
  let rejectEdit!: (e: unknown) => void;
  const editCalls: string[] = [];
  const slowApi: BoardEditApi = {
    stage: true,
    edit: (projectId) => {
      editCalls.push(projectId);
      return new Promise((_, rej) => { rejectEdit = rej; });
    },
  };
  const b1: BoardModel = { projectId: 'p-1', project: 'P1', shared: true, folders: [], leases: [], tasks: [task('1', 'One')] };
  const b2: BoardModel = { projectId: 'p-2', project: 'P2', shared: true, folders: [], leases: [], tasks: [{ ...task('2', 'Two'), id: 'p-2/2' }] };
  const moveToTodo = async (id: string) => {
    const card = host.querySelector(`[data-task-id="${id}"]`) as HTMLElement;
    await act(async () => { card.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 10, clientY: 10 })); });
    const moveTo = [...document.querySelectorAll('[role="menuitem"]')].find(el => el.textContent?.includes(t('board-menu-move-to'))) as HTMLElement;
    await act(async () => { moveTo.click(); });
    const todo = [...document.querySelectorAll('[role="menuitem"]')].find(el => el.textContent?.includes(t('board-col-todo'))) as HTMLElement;
    await act(async () => { todo.click(); });
  };
  act(() => root.render(<BoardEditContext.Provider value={slowApi}><BoardColumns board={b1} /><ContextMenuHost /></BoardEditContext.Provider>));
  await moveToTodo('p/1');

  act(() => root.render(<BoardEditContext.Provider value={slowApi}><BoardColumns board={b2} /><ContextMenuHost /></BoardEditContext.Provider>));
  await act(async () => { rejectEdit(new Error('stale')); });
  expect(host.querySelector('[role="status"]')).toBeNull();

  await moveToTodo('p-2/2');
  expect(editCalls).toEqual(['p-1', 'p-2']);
});
