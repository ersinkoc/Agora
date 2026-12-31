// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import type { BoardModel, BoardTaskModel } from '../net/view';

// How often each card is drawn: its number is drawn once in every drawing of it.
const draws = vi.hoisted(() => new Map<string, number>());
vi.mock('./TaskNumber', async (original) => {
  const real = await original<typeof import('./TaskNumber')>();
  return { ...real, TaskNumber: ({ id }: { id: string }) => { draws.set(id, (draws.get(id) ?? 0) + 1); return null; } };
});
import { BoardColumns } from './BoardBody';
import { BoardEditContext } from './boardContexts';

const task = (n: number): BoardTaskModel => ({ id: `p/t-${n}`, taskId: `t-${n}`, title: `Task ${n}`,
  status: 'claimed', owner: `agent ${n}`, ownerId: `m/a-${n}`, ownerState: 'working', machine: { id: 'm', name: 'laptop' }, fields: { labels: ['x'] } });
const board = (): BoardModel => ({ projectId: 'p', project: 'P', shared: true, leases: [],
  folders: [{ nodeId: 'm', machine: 'laptop', path: '/p' }], tasks: Array.from({ length: 6 }, (_, i) => task(i + 1)) });
const editing = { edit: async () => undefined, takeBack: async () => undefined, read: async () => ({}) } as never;

let host: HTMLDivElement; let root: Root;
const draw = (b: BoardModel) => act(async () => { root.render(<BoardEditContext.Provider value={editing}><BoardColumns board={b} /></BoardEditContext.Provider>); });
const card = (n: number) => host.querySelector<HTMLElement>(`[data-task-id="p/t-${n}"]`)!;
beforeEach(async () => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.body.appendChild(document.createElement('div')); root = createRoot(host);
  await draw(board()); draws.clear();
});
afterEach(async () => { await act(async () => root.unmount()); host.remove(); vi.unstubAllGlobals(); });

test('a dragged card moves without drawing the board; only a new target does', async () => {
  let frame: FrameRequestCallback | undefined;
  vi.stubGlobal('requestAnimationFrame', (f: FrameRequestCallback) => { frame = f; return 1; });
  vi.stubGlobal('cancelAnimationFrame', () => undefined);
  let under: Element = card(1);
  document.elementFromPoint = () => under;
  const send = (type: string, x: number, y: number, at: EventTarget = window) => act(async () => {
    at.dispatchEvent(Object.assign(new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0 }), { pointerId: 7, isPrimary: true, pointerType: 'mouse' }));
  });
  const tick = () => act(async () => { const f = frame; frame = undefined; f?.(performance.now()); });
  await send('pointerdown', 10, 10, card(1));
  await send('pointermove', 60, 60); await tick();
  const ghost = host.querySelector<HTMLElement>('[data-board-drag-ghost]')!;
  expect([ghost.style.left, ghost.style.top, ghost.textContent]).toEqual(['72px', '72px', 'Task 1']);
  draws.clear();
  const seen: MutationRecord[] = [];
  const watch = new MutationObserver(list => seen.push(...list));
  watch.observe(host, { attributes: true, childList: true, subtree: true });
  for (let i = 1; i <= 10; i++) { await send('pointermove', 60 + i, 60 + i); await tick(); }
  await Promise.resolve();
  expect([ghost.style.left, ghost.style.top]).toEqual(['82px', '82px']);
  expect([...draws]).toEqual([]);
  expect(seen.every(change => change.target === ghost)).toBe(true);
  watch.disconnect();
  // A column where the card may go is a new target: the board says so.
  const backlog = () => host.querySelector<HTMLElement>('[data-column="backlog"]')!;
  expect(backlog().className).not.toContain('ring-2');
  under = backlog();
  await send('pointermove', 75, 75); await tick();
  expect(backlog().className).toContain('ring-2');
  expect(draws.size).toBeGreaterThan(0);
  under = document.body;
  await send('pointerup', 80, 80);
  expect(host.querySelector('[data-board-drag-ghost]')).toBeNull();
});
