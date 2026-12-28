// @vitest-environment jsdom
// t-10932: a task's "Depends on" chips show each task's number and open that task's details in place.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { BoardEditApi } from '../net/boardEdit';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardEditContext } from './boardContexts';
import { BoardColumns } from './BoardBody';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const task = (id: string, title: string): BoardTaskModel => ({ id: `p/${id}`, taskId: id, title, status: 'open', owner: '' });
const board: BoardModel = { projectId: 'p', project: 'shop', shared: true, folders: [], leases: [],
  tasks: [task('t-1', 'Ship the parser'), task('t-2', 'Write the lexer')] };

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
});

const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });
const dialog = () => document.querySelector('[data-board-task-dialog]');

it('opens the dependency the board shows, by its title and number, and shows one it does not as a plain tag', async () => {
  const read = vi.fn(async (_project: string, id: string) => (id === 't-1' ? { detail: '', dependsOn: ['t-2', 't-404'] } : { detail: 'Lexer notes' }));
  act(() => root.render(<BoardEditContext.Provider value={{ read } as unknown as BoardEditApi}><BoardColumns board={board} /></BoardEditContext.Provider>));
  const details = [...host.querySelectorAll<HTMLButtonElement>('[data-task-id="p/t-1"] button')].find(b => b.getAttribute('aria-label')?.startsWith('Details for'));
  act(() => details?.click());
  await flush();
  const chip = dialog()?.querySelector<HTMLButtonElement>('[data-task-dependency="t-2"]');
  expect(chip?.textContent).toBe('Write the lexert-2');
  expect(chip?.getAttribute('aria-label')).toBe('Open t-2: Write the lexer');
  // Not on the board: a tag with its number only, nothing to open.
  expect(dialog()?.querySelector('[data-task-dependency="t-404"]')).toBeNull();
  expect(dialog()?.querySelector('section ul')?.textContent).toContain('t-404');
  act(() => chip?.click());
  await flush();
  expect(read).toHaveBeenLastCalledWith('p', 't-2');
  expect(dialog()?.textContent).toContain('Write the lexer');
  expect(dialog()?.textContent).toContain('Lexer notes');
  expect(document.querySelectorAll('[data-board-task-dialog]')).toHaveLength(1);
});
