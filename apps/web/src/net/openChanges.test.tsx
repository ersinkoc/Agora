// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { ASK_EVERY_MS, RETRY_MS, attachOpenChanges, openChanges } from './openChanges';

const sent: [string, object][] = [];
let closers: (() => void)[] = [];
const open = (ref: Parameters<typeof openChanges>[0]) => { const c = openChanges(ref); closers.push(c); return c; };
const page = (state: 'visible' | 'hidden') => {
  Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => state });
  document.dispatchEvent(new Event('visibilitychange'));
};
const tree = { node: 'n', id: 'w' };
const asks = { gitStatus: { worktreeId: 'w' } };

beforeEach(() => {
  vi.useFakeTimers();
  sent.length = 0;
  closers = [];
  page('visible');
  attachOpenChanges(async (node, body) => { sent.push([node, body]); });
});
afterEach(() => { for (const c of closers) c(); attachOpenChanges(undefined); vi.useRealTimers(); });

it('asks again while a view stays open, and stops when it closes', () => {
  const close = open(tree);
  vi.advanceTimersByTime(ASK_EVERY_MS - 1);
  expect(sent).toEqual([]);
  vi.advanceTimersByTime(1);
  expect(sent).toEqual([['n', asks]]);
  vi.advanceTimersByTime(ASK_EVERY_MS);
  expect(sent).toHaveLength(2);
  close();
  vi.advanceTimersByTime(ASK_EVERY_MS * 3);
  expect(sent).toHaveLength(2);
  expect(vi.getTimerCount()).toBe(0);
});

it('asks once for a folder two views show, until the last one closes', () => {
  const first = open(tree);
  open(tree);
  vi.advanceTimersByTime(ASK_EVERY_MS);
  expect(sent).toHaveLength(1);
  first();
  first();
  vi.advanceTimersByTime(ASK_EVERY_MS);
  expect(sent).toHaveLength(2);
});

it('asks nothing while the page is hidden, and at once when it is shown after a long time', () => {
  open(tree);
  page('hidden');
  vi.advanceTimersByTime(ASK_EVERY_MS * 3);
  expect(sent).toEqual([]);
  page('visible');
  expect(sent).toEqual([['n', asks]]);
  page('hidden');
  page('visible');
  expect(sent).toHaveLength(1);
});

it('asks a folder without a worktree of its own through workspace.query', () => {
  open({ node: 'n', id: 'd', directory: true });
  vi.advanceTimersByTime(ASK_EVERY_MS);
  expect(sent).toEqual([['n', { workspaceQuery: { workspaceId: 'd', operation: 'status' } }]]);
});

it('tries a failed question once more after a minute, then waits its usual time', async () => {
  let asked = 0;
  attachOpenChanges(() => { asked++; return Promise.reject(new Error('refused')); });
  open(tree);
  await vi.advanceTimersByTimeAsync(ASK_EVERY_MS);
  expect(asked).toBe(1);
  await vi.advanceTimersByTimeAsync(RETRY_MS);
  expect(asked).toBe(2);
  await vi.advanceTimersByTimeAsync(ASK_EVERY_MS - RETRY_MS);
  expect(asked).toBe(2);
  await vi.advanceTimersByTimeAsync(RETRY_MS);
  expect(asked).toBe(3);
});
