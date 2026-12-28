// @vitest-environment jsdom
// t-10886: the Board shows each task's number and finds a task by it.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { ALL_TASKS, choreTasks, matches } from './boardChores';
import { BoardColumns } from './BoardBody';
import { BoardEditContext } from './boardContexts';
import type { BoardEditApi } from '../net/boardEdit';
import { taskNumberOf } from './TaskNumber';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const task = (taskId: string, title: string): BoardTaskModel => ({ id: `p/${taskId}`, taskId, title, status: 'open', owner: '' });

describe('a task number', () => {
  it('is a recorded task\'s id, never a card the board has not answered yet', () => {
    expect(taskNumberOf('t-6641')).toBe('t-6641');
    expect(taskNumberOf('local:abc')).toBeUndefined();
    expect(taskNumberOf(undefined)).toBeUndefined();
    expect(taskNumberOf('')).toBeUndefined();
  });

  it('finds a task in the Board filter as "t-6641", "T-6641" or "6641", and a local card never by its local id', () => {
    const tasks = [task('t-6641', 'Codex accounts'), task('t-10886', 'Task numbers'), task('local:x9', 'Not yet sent')];
    const found = (text: string) => choreTasks(tasks, { ...ALL_TASKS, text }).map(item => item.taskId);
    expect(found('t-6641')).toEqual(['t-6641']);
    expect(found('T-6641')).toEqual(['t-6641']);
    expect(found('6641')).toEqual(['t-6641']);
    expect(found('10886 numbers')).toEqual(['t-10886']);
    expect(found('x9')).toEqual([]);
    expect(matches(task('t-1', 'Release'), 'release')).toBe(true);
  });
});

describe('a card', () => {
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
    host.remove();
    vi.unstubAllGlobals();
  });

  it('shows its number, which copies it without selecting the card', async () => {
    const writeText = vi.fn(() => Promise.resolve());
    vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText } });
    const board: BoardModel = { projectId: 'p', project: 'shop', folders: [], leases: [],
      tasks: [task('t-6641', 'Codex accounts'), task('local:x9', 'Not yet sent')] };
    act(() => root.render(<BoardColumns board={board} />));
    const number = host.querySelector<HTMLButtonElement>('[data-task-id="p/t-6641"] [data-task-number]');
    expect(number?.textContent).toBe('t-6641');
    expect(number?.getAttribute('aria-label')).toBe('Task t-6641, copy its number');
    expect(host.querySelector('[data-task-id="p/local:x9"] [data-task-number]')).toBeNull();
    await act(async () => { number?.click(); await Promise.resolve(); });
    expect(writeText).toHaveBeenCalledWith('t-6641');
    expect(host.querySelector('[data-task-id="p/t-6641"]')?.getAttribute('data-selected')).toBeNull();
    expect(number?.getAttribute('aria-label')).toBe('Copied t-6641');
  });

  it('shows its number in the details, which open with the keyboard on Close, as before the number came first', () => {
    const board: BoardModel = { projectId: 'p', project: 'shop', shared: true, folders: [], leases: [], tasks: [task('t-6641', 'Codex accounts')] };
    const api = { read: vi.fn(() => new Promise(() => {})) } as unknown as BoardEditApi;
    act(() => root.render(<BoardEditContext.Provider value={api}><BoardColumns board={board} /></BoardEditContext.Provider>));
    const details = [...host.querySelectorAll<HTMLButtonElement>('[data-task-id="p/t-6641"] button')].find(b => b.getAttribute('aria-label')?.startsWith('Details for'));
    act(() => details?.click());
    const dialog = document.querySelector('[data-board-task-dialog]');
    expect(dialog?.querySelector('header [data-task-number]')?.textContent).toBe('t-6641');
    expect(document.activeElement?.getAttribute('aria-label')).toBe('Close');
  });

  // t-16326: the number stands in the card's head whether or not the card has details, and a press on the title opens them.
  it('sits in the card head, and the title opens the details', () => {
    const board: BoardModel = { projectId: 'p', project: 'shop', shared: true, folders: [], leases: [], tasks: [task('t-6641', 'Codex accounts')] };
    act(() => root.render(<BoardColumns board={board} />));
    expect(host.querySelector('.board-card__head [data-task-number]')).not.toBeNull();
    act(() => host.querySelector<HTMLButtonElement>('[data-task-select]')?.click());
    expect(document.querySelector('[data-board-task-dialog]')).toBeNull();
    const api = { read: vi.fn(() => new Promise(() => {})) } as unknown as BoardEditApi;
    act(() => root.render(<BoardEditContext.Provider value={api}><BoardColumns board={board} /></BoardEditContext.Provider>));
    expect(host.querySelectorAll('.board-card__head [data-task-number]')).toHaveLength(1);
    act(() => host.querySelector<HTMLButtonElement>('[data-task-select]')?.click());
    expect(document.querySelector('[data-board-task-dialog]')).not.toBeNull();
  });

  it('opens the details from the card itself, but not while words are marked, nor from its own controls (t-16326)', () => {
    const board: BoardModel = { projectId: 'p', project: 'shop', shared: true, folders: [], leases: [], tasks: [task('t-6641', 'Codex accounts')] };
    const api = { read: vi.fn(() => new Promise(() => {})) } as unknown as BoardEditApi;
    act(() => root.render(<BoardEditContext.Provider value={api}><BoardColumns board={board} /></BoardEditContext.Provider>));
    const card = host.querySelector<HTMLElement>('[data-task-id="p/t-6641"]')!;
    const open = () => document.querySelector('[data-board-task-dialog]');
    const marked = vi.spyOn(globalThis, 'getSelection').mockReturnValue({ toString: () => 'Codex' } as Selection);
    act(() => card.click());
    expect(open()).toBeNull();
    marked.mockRestore();
    act(() => card.querySelector<HTMLButtonElement>('[aria-haspopup="menu"]')?.click());
    act(() => card.querySelector<HTMLButtonElement>('[data-task-number]')?.click());
    expect(open()).toBeNull();
    act(() => card.click());
    expect(open()).not.toBeNull();
  });
});
