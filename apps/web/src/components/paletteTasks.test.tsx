// @vitest-environment jsdom
// t-10886: the command palette finds a task by its number and opens it on the Board.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { BoardEditApi } from '../net/boardEdit';
import { openFoundTask, taskNumberQuery, taskRefLookup, tasksByNumber } from '../net/paletteTasks';
import { takePlaceRequest } from '../layout/requests';
import { boardKey, type BoardModel, type BoardTaskModel } from '../net/view';
import { BoardEditContext } from './BoardTaskDetails';
import { BoardColumns } from './BoardView';
import { askOpenTask, takeOpenTask } from './boardQuery';
import { CommandPalette, type PaletteItem } from './CommandPalette';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const task = (project: string, taskId: string, title = `Task ${taskId}`): BoardTaskModel =>
  ({ id: `${project}/${taskId}`, taskId, title, status: 'open', owner: '' });
const board = (projectId: string, tasks: BoardTaskModel[], extra: Partial<BoardModel> = {}): BoardModel =>
  ({ projectId, project: projectId, shared: true, folders: [], leases: [], tasks, ...extra });

describe('a task number in the palette', () => {
  it('is only a number, with or without its "t-" or "#"', () => {
    expect(taskNumberQuery('t-6641')).toBe('6641');
    expect(taskNumberQuery(' T-6641 ')).toBe('6641');
    expect(taskNumberQuery('6641')).toBe('6641');
    expect(taskNumberQuery('#6641')).toBe('6641');
    expect(taskNumberQuery('t6641')).toBe('6641');
    // A machine's own board numbers its tasks by time (t-10920's end-to-end check found them missing).
    expect(taskNumberQuery('t-1797656984306001')).toBe('1797656984306001');
    expect(taskNumberQuery('1797656984306001')).toBe('1797656984306001');
    expect(taskNumberQuery('t-123456789012345678901')).toBeUndefined();
    expect(taskNumberQuery('theme')).toBeUndefined();
    expect(taskNumberQuery('6641 codex')).toBeUndefined();
    expect(taskNumberQuery('')).toBeUndefined();
  });

  it('finds the exact task first, then those its number starts, on the board each project shows, never a local card', () => {
    const shown = board('p', [task('p', 't-664'), task('p', 't-66410'), task('p', 't-6641'), task('p', 't-1664'), task('p', 'local:6641')]);
    const writer = board('p', [task('p', 't-6642')], { writer: { id: 'n1', name: 'laptop' } });
    const other = board('q', [task('q', 't-66411')]);
    const found = (q: string) => tasksByNumber([shown, writer, other], q).map(x => x.number);
    expect(found('t-6641')).toEqual(['t-6641', 't-66410', 't-66411']);
    expect(found('664')).toEqual(['t-664', 't-6641', 't-66410', 't-66411']);
    expect(found('6642')).toEqual([]);
    expect(found('release')).toEqual([]);
    expect(tasksByNumber([shown], '6', 2).map(x => x.number)).toEqual(['t-664', 't-6641']);
    // Two projects' boards with the same number say whose each is; a number of its own says nothing more.
    const twin = board('q', [task('q', 't-6641')]);
    expect(tasksByNumber([shown, twin], '6641').map(x => [x.number, x.project])).toEqual([['t-6641', 'p'], ['t-6641', 'q'], ['t-66410', undefined]]);
  });

  it('finds a task on a board a machine alone writes, by its long number or its first digits', () => {
    const machine = board('m', [task('m', 't-1797656984306001', 'Start here'), task('m', 't-1797656984306002')], { writer: { id: 'n1', name: 'laptop' }, teamOnly: true });
    expect(tasksByNumber([machine], 't-1797656984306001').map(x => x.number)).toEqual(['t-1797656984306001']);
    expect(tasksByNumber([machine], '17976569843060').map(x => x.number)).toEqual(['t-1797656984306001', 't-1797656984306002']);
    expect(taskRefLookup([machine])('t-1797656984306001')?.title).toBe('Start here');
  });
});

describe('opening a found task', () => {
  // CI's e2e-task-numbers (2026-12-20): a request without the tab landed on the project's Overview, where no columns take the ask.
  it('asks for its project on the Tasks tab, and for its details there', () => {
    const b = board('p1', [task('p1', 't-7')]);
    openFoundTask({ board: b, task: b.tasks[0]! });
    expect(takePlaceRequest()).toEqual({ place: 'board', item: 'p1', section: 'columns' });
    takeOpenTask();
  });
});

describe('the palette and the board', () => {
  let host: HTMLDivElement;
  let root: Root;
  beforeEach(() => {
    setLanguage('en');
    host = document.createElement('div');
    document.body.append(host);
    root = createRoot(host);
  });
  afterEach(() => {
    act(() => root.unmount());
    document.body.replaceChildren();
    takeOpenTask();
  });

  it('lists what `more` makes for a query first, and nothing of it before one is typed', () => {
    const more = vi.fn((q: string): PaletteItem[] => q === '6641' ? [{ id: 'task-6641', label: 'Open t-6641: Codex accounts', run: () => {}, group: 'tasks' }] : []);
    act(() => root.render(<CommandPalette items={[{ id: 'theme', label: 'Theme 6641', run: () => {} }]} more={more} onClose={() => {}} />));
    expect(document.querySelector('[id="palette-task-6641"]')).toBeNull();
    const input = document.querySelector<HTMLInputElement>('.palette input')!;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, '6641');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    const rows = [...document.querySelectorAll('[role="option"]')].map(r => r.textContent);
    expect(rows[0]).toBe('Open t-6641: Codex accounts');
    expect(more).toHaveBeenCalledWith('6641');
  });

  it('opens the asked task\'s details over the columns, once', () => {
    const shown = board('p', [task('p', 't-1', 'Write the parser'), task('p', 't-6641', 'Codex accounts')]);
    const api = { read: vi.fn(() => new Promise(() => {})) } as unknown as BoardEditApi;
    const draw = () => act(() => root.render(<BoardEditContext.Provider value={api}><BoardColumns board={shown} queryKey={boardKey(shown)} /></BoardEditContext.Provider>));
    draw();
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    act(() => askOpenTask(boardKey(shown), 'p/t-6641'));
    expect(document.querySelector('[role="dialog"]')?.textContent).toContain('Codex accounts');
    expect(api.read).toHaveBeenCalled();
    act(() => askOpenTask('another', 'p/t-1'));
    expect(document.querySelectorAll('[role="dialog"]')).toHaveLength(1);
  });
});
