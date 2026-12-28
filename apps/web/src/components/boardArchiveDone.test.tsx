// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { BoardEditApi } from '../net/boardEdit';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardEditContext } from './boardContexts';
import { BoardColumns } from './BoardBody';
import { archivableDone } from './ArchiveDone';
import { saveLanePrefs } from './boardColumnPrefs';

// t-7127: "Archive all Done" at the head of the Done column, for the owner of a shared board.
const task = (id: string, status: BoardTaskModel['status'] = 'done', extra: Partial<BoardTaskModel> = {}): BoardTaskModel =>
  ({ id: `p/${id}`, taskId: id, title: `Task ${id}`, status, owner: status === 'open' ? '' : 'Ada', ...extra });
const board = (tasks: BoardTaskModel[], extra: Partial<BoardModel> = {}): BoardModel => ({ projectId: 'p', project: 'Release', shared: true, folders: [], leases: [], tasks, ...extra });

let host: HTMLDivElement;
let root: Root;
beforeEach(() => { vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true); setLanguage('en'); /* Done starts folded (t-16326) */ saveLanePrefs('hub:p', { 'col:done': { fold: false } }); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });

const render = (model: BoardModel, api?: BoardEditApi) =>
  act(() => root.render(<BoardEditContext.Provider value={api}><BoardColumns board={model} /></BoardEditContext.Provider>));
const q = <E extends Element = HTMLElement>(s: string) => document.querySelector<E>(s);
const press = async (s: string) => { await act(async () => { q<HTMLButtonElement>(s)!.click(); await new Promise(r => setTimeout(r, 0)); }); };

it('lists the recorded Done tasks and leaves a machine board\'s local ids and other columns alone', () => {
  expect(archivableDone([task('t-1'), task('t-2', 'open'), task('local:x'), task('t-3'), task('t-4', 'review')])).toEqual(['t-1', 't-3']);
});

it('is offered in the Done column only on a shared board the window edits, with something in Done', () => {
  const edit = vi.fn(async () => {});
  render(board([task('t-1')]), { edit });
  expect(q('[data-column="done"] [data-board-archive-done]')?.textContent).toBe(t('board-archive-done'));
  expect(document.querySelectorAll('[data-board-archive-done]')).toHaveLength(1);
  render(board([task('t-1')]), {});
  expect(q('[data-board-archive-done]')).toBeNull();
  render(board([task('t-1')], { shared: false }), { edit });
  expect(q('[data-board-archive-done]')).toBeNull();
  render(board([task('t-1')], { frozen: true }), { edit });
  expect(q('[data-board-archive-done]')).toBeNull();
  render(board([task('t-1', 'open')]), { edit });
  expect(q('[data-board-archive-done]')).toBeNull();
});

it('asks first, then archives every Done task one after another and says so', async () => {
  const order: string[] = [];
  const edit = vi.fn(async (_p: string, e: { archive?: { taskId?: string | null } | null }) => { order.push(e.archive?.taskId ?? ''); });
  render(board([task('t-1'), task('t-2', 'open'), task('t-3'), task('t-4')]), { edit });
  await press('[data-board-archive-done]');
  expect(edit).not.toHaveBeenCalled();
  expect(q('[data-board-archive-done-panel="ask"]')?.textContent).toContain(t('board-archive-done-confirm', { count: 3 }));
  await press('[data-board-archive-done-go]');
  expect(edit).toHaveBeenCalledTimes(3);
  expect(order).toEqual(['t-1', 't-3', 't-4']);
  expect(edit).toHaveBeenCalledWith('p', { archive: { taskId: 't-1', archived: true } });
  expect(q('[data-board-archive-done-end]')?.textContent).toBe(t('board-archive-done-finished', { count: 3 }));
});

it('Cancel on the question sends nothing', async () => {
  const edit = vi.fn(async () => {});
  render(board([task('t-1')]), { edit });
  await press('[data-board-archive-done]');
  const cancel = [...document.querySelectorAll<HTMLButtonElement>('[data-board-archive-done-panel] button')].find(b => b.textContent === t('give-cancel'))!;
  await act(async () => cancel.click());
  expect(edit).not.toHaveBeenCalled();
  expect(q('[data-board-archive-done]')).not.toBeNull();
});

it('stops at the first refusal and says how far it got and why', async () => {
  const edit = vi.fn(async (_p: string, e: { archive?: { taskId?: string | null } | null }) => { if (e.archive?.taskId === 't-2') throw { code: 'auth.forbidden' }; });
  render(board([task('t-1'), task('t-2'), task('t-3')]), { edit });
  await press('[data-board-archive-done]');
  await press('[data-board-archive-done-go]');
  expect(edit).toHaveBeenCalledTimes(2);
  const end = q('[data-board-archive-done-end]')!;
  expect(end.textContent).toBe(t('board-archive-done-failed', { done: 1, total: 3, reason: t('board-task-forbidden') }));
  expect(end.getAttribute('role')).toBe('alert');
});

it('Cancel while running stops after the task in flight', async () => {
  let release: () => void = () => {};
  const edit = vi.fn(async () => { await new Promise<void>(r => { release = r; }); });
  render(board([task('t-1'), task('t-2'), task('t-3')]), { edit });
  await press('[data-board-archive-done]');
  await press('[data-board-archive-done-go]');
  expect(q('[data-board-archive-done-progress]')?.textContent).toBe(t('board-archive-done-progress', { done: 0, total: 3 }));
  const cancel = [...document.querySelectorAll<HTMLButtonElement>('[data-board-archive-done-panel] button')].find(b => b.textContent === t('give-cancel'))!;
  await act(async () => cancel.click());
  await act(async () => { release(); await new Promise(r => setTimeout(r, 0)); });
  expect(edit).toHaveBeenCalledTimes(1);
  expect(q('[data-board-archive-done-end]')?.textContent).toBe(t('board-archive-done-stopped', { done: 1, total: 3 }));
});

it('speaks Turkish with the Bitti column\'s name', () => {
  setLanguage('tr');
  render(board([task('t-1')]), { edit: vi.fn(async () => {}) });
  expect(q('[data-board-archive-done]')?.textContent).toBe(t('board-archive-done'));
  expect(t('board-archive-done-confirm', { count: 2 })).toContain('Bitti');
});

it('stops and resets an in-flight archive run when switching to another project board', async () => {
  let release: () => void = () => {};
  const edit = vi.fn(async () => { await new Promise<void>(r => { release = r; }); });
  render(board([task('t-1'), task('t-2')]), { edit });
  await press('[data-board-archive-done]');
  await press('[data-board-archive-done-go]');
  expect(q('[data-board-archive-done-panel="run"]')).toBeTruthy();

  render(board([], { projectId: 'other', project: 'Other' }), { edit });
  await act(async () => { release(); await new Promise(r => setTimeout(r, 0)); });
  expect(edit).toHaveBeenCalledTimes(1);
  expect(q('[data-board-archive-done-panel]')).toBeNull();
});
