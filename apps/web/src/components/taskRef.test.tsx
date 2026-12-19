// @vitest-environment jsdom
// t-10886: a task's number written in text opens that task on the Board.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { taskRefLookup } from '../net/paletteTasks';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { TaskRefContext, TaskRefText, taskRefPieces, type TaskRefLookup } from './TaskRef';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const refs = (text: string) => taskRefPieces(text).filter((p) => p.ref).map((p) => p.ref);
const task = (project: string, taskId: string, title = `Task ${taskId}`): BoardTaskModel =>
  ({ id: `${project}/${taskId}`, taskId, title, status: 'open', owner: '' });
const board = (projectId: string, tasks: BoardTaskModel[], extra: Partial<BoardModel> = {}): BoardModel =>
  ({ projectId, project: projectId, shared: true, folders: [], leases: [], tasks, ...extra });

describe('a task number in text', () => {
  it('stands as a word of its own, at a sentence\'s end too, in either case', () => {
    expect(refs('Pushed t-6641, then T-10886.')).toEqual(['t-6641', 't-10886']);
    expect(refs('(t-12) and "t-13": done')).toEqual(['t-12', 't-13']);
    expect(taskRefPieces('see t-12 now').map((p) => p.text)).toEqual(['see ', 't-12', ' now']);
    // A machine's own board numbers its tasks by time; a longer run of digits than any number is no number.
    expect(refs('Please start with t-1797656984306001; then t-123456789012345678901.')).toEqual(['t-1797656984306001']);
  });

  it('is never part of a name, a path or an address', () => {
    expect(refs('t-12.md src/t-12 #t-12 x@t-12 t-12_x t-12-old at-12 https://x.dev/t-12 t-12a')).toEqual([]);
    expect(taskRefPieces('no numbers')).toEqual([{ text: 'no numbers' }]);
    expect(taskRefPieces('')).toEqual([{ text: '' }]);
  });

  it('names exactly one task, in the text\'s project when one is named, never one on a board a machine writes', () => {
    const lookup = taskRefLookup([
      board('p', [task('p', 't-1', 'Parser'), task('p', 't-5')]),
      board('q', [task('q', 't-5')]),
      board('p', [task('p', 't-9')], { writer: { id: 'n1', name: 'laptop' } }),
    ]);
    expect(lookup('t-1')?.title).toBe('Parser');
    expect(lookup('T-1')?.title).toBe('Parser');
    expect(lookup('t-5')).toBeUndefined();
    expect(lookup('t-5', 'q')?.title).toBe('Task t-5');
    expect(lookup('t-1', 'q')).toBeUndefined();
    expect(lookup('t-9')).toBeUndefined();
    expect(lookup('t-404')).toBeUndefined();
  });
});

describe('a task number drawn in text', () => {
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
  });

  it('opens a task the window knows, after `onFollow`, and leaves the others as text', () => {
    const order: string[] = [];
    const lookup: TaskRefLookup = (n) => n === 't-6641' ? { title: 'Codex accounts', open: () => order.push('open') } : undefined;
    const onFollow = vi.fn(() => order.push('follow'));
    act(() => root.render(<TaskRefContext.Provider value={lookup}><p><TaskRefText text="See t-6641 and t-1." onFollow={onFollow} /></p></TaskRefContext.Provider>));
    expect(host.textContent).toBe('See t-6641 and t-1.');
    const links = host.querySelectorAll<HTMLButtonElement>('[data-task-ref]');
    expect(links).toHaveLength(1);
    expect(links[0]?.getAttribute('aria-label')).toBe('Open t-6641: Codex accounts');
    act(() => links[0]?.click());
    expect(order).toEqual(['follow', 'open']);
  });

  it('is text alone without the window\'s Board, and a hidden character never hides inside a link', () => {
    act(() => root.render(<p><TaskRefText text="t-6641" /></p>));
    expect(host.querySelector('[data-task-ref]')).toBeNull();
    const lookup: TaskRefLookup = () => ({ title: 'x', open: () => {} });
    act(() => root.render(<TaskRefContext.Provider value={lookup}><p><TaskRefText text={'t-66\u202e41 t-7'} /></p></TaskRefContext.Provider>));
    expect([...host.querySelectorAll('[data-task-ref]')].map((b) => b.textContent)).toEqual(['t-7']);
    expect(host.textContent).toContain('\\u{202e}');
  });
});
