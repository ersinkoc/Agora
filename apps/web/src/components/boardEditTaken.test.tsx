// @vitest-environment jsdom
// F518995: a task taken while it is being edited keeps the editor and what was typed, with Save off and who took it; nothing is saved over
// the claim, and Cancel goes back to the task as it is now.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { BoardEditApi } from '../net/boardEdit';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardEditContext } from './BoardTaskDetails';
import { BoardColumns } from './BoardView';

const task = (status: BoardTaskModel['status'], extra: Partial<BoardTaskModel> = {}): BoardTaskModel => ({ id: 'p/t-1', taskId: 't-1', title: 'Task t-1', status, owner: '', ...extra });
const model = (t1: BoardTaskModel): BoardModel => ({ projectId: 'p', project: 'Release', shared: true, folders: [], leases: [], tasks: [t1] });
let host: HTMLDivElement;
let root: Root;
beforeEach(() => { vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true); setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });

it('keeps an edit in progress when another window takes the task, says who, and saves nothing over the claim', async () => {
  const edit = vi.fn(async () => {});
  const api: BoardEditApi = { edit, read: vi.fn(async () => ({ detail: 'Old detail', claimRevision: 0 })) };
  const render = (m: BoardModel) => act(() => root.render(<BoardEditContext.Provider value={api}><BoardColumns board={m} /></BoardEditContext.Provider>));
  const button = (name: string) => [...document.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent?.trim()) === name);
  const form = () => document.querySelector<HTMLFormElement>('[data-board-task-dialog] form');
  render(model(task('open')));
  await act(async () => button('Details for Task t-1')!.click());
  await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
  await act(async () => button(t('board-task-edit'))!.click());
  await act(async () => {
    const input = form()!.querySelector('input')!;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, 'A better title');
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  render(model(task('claimed', { owner: 'claude · amber' })));
  expect(form()!.querySelector('input')!.value).toBe('A better title');
  expect(document.querySelector('[data-board-editor-paused="board-task-taken-meanwhile-by"]')?.textContent)
    .toBe(t('board-task-taken-meanwhile-by', { who: 'claude · amber' }));
  expect(form()!.querySelector<HTMLButtonElement>('button[type="submit"]')!.disabled).toBe(true);
  act(() => form()!.requestSubmit());
  expect(edit).not.toHaveBeenCalled();
  // Cancel: back to the task as it is now, its details not paused.
  await act(async () => button(t('give-cancel'))!.click());
  expect(form()).toBeNull();
  expect(document.querySelector('[data-board-details-paused]')).toBeNull();
  expect(document.querySelector('[data-board-task-dialog]')).not.toBeNull();
});

it('stays paused when the task is open again, and says no longer open for a task finished elsewhere', async () => {
  const edit = vi.fn(async () => {});
  const api: BoardEditApi = { edit, read: vi.fn(async () => ({ detail: 'Old detail', claimRevision: 0 })) };
  const render = (m: BoardModel) => act(() => root.render(<BoardEditContext.Provider value={api}><BoardColumns board={m} /></BoardEditContext.Provider>));
  const button = (name: string) => [...document.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent?.trim()) === name);
  const form = () => document.querySelector<HTMLFormElement>('[data-board-task-dialog] form');
  render(model(task('open')));
  await act(async () => button('Details for Task t-1')!.click());
  await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
  await act(async () => button(t('board-task-edit'))!.click());
  render(model(task('done')));
  expect(document.querySelector('[data-board-editor-paused]')?.textContent).toBe(t('board-task-closed-meanwhile'));
  render(model(task('open', { title: 'Renamed elsewhere' })));
  expect(form()).not.toBeNull();
  expect(form()!.querySelector<HTMLButtonElement>('button[type="submit"]')!.disabled).toBe(true);
});
