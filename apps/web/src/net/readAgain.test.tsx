// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { READ_BYTES, READ_LOST_MS, READ_MS, useReadAgain } from './readAgain';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// t-14323: an agent at work moves its folder's counts every few seconds; what that may cost a view that shows the folder.
let host: HTMLElement;
let root: Root;
let shown: DocumentVisibilityState;
let hook: ReturnType<typeof useReadAgain>;
const View = ({ mark, since }: { mark: string; since: number }) => { hook = useReadAgain(1, mark, since); return null; };
const say = (mark: string, since = 1) => act(async () => { root.render(<View mark={mark} since={since} />); });
const pass = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });
const page = (state: DocumentVisibilityState) => act(async () => { shown = state; document.dispatchEvent(new Event('visibilitychange')); });
beforeEach(async () => {
  vi.useFakeTimers();
  shown = 'visible';
  vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => shown);
  host = document.createElement('div'); root = createRoot(host);
  await say('0');
});
afterEach(() => { act(() => root.unmount()); vi.restoreAllMocks(); vi.useRealTimers(); });

it('reads at once after a quiet time, then at most once per five seconds, and never misses the last move', async () => {
  await pass(READ_MS);
  expect(hook.turn).toBe(0);
  await say('1');
  expect(hook.turn).toBe(1);
  for (let i = 2; i <= 9; i++) { await pass(500); await say(String(i)); }
  expect(hook.turn).toBe(1);
  await pass(1000);
  expect(hook.turn).toBe(2);
  await pass(60_000);
  expect(hook.turn).toBe(2);
});

it('reads nothing while the page is hidden, and once when it is in view again', async () => {
  await pass(READ_MS);
  await page('hidden');
  for (let i = 1; i <= 20; i++) { await say(String(i)); await pass(READ_MS); }
  expect(hook.turn).toBe(0);
  await page('visible');
  expect(hook.turn).toBe(1);
  await page('hidden'); await page('visible'); await pass(60_000);
  expect(hook.turn).toBe(1);
});

it('starts no read while the last one is on its way', async () => {
  let end = (_: string) => {};
  let fail = () => {};
  await act(async () => {
    void hook.reading(new Promise<string>((r) => { end = r; }), (s) => s.length);
    hook.reading(new Promise<string>((_, no) => { fail = () => no(new Error('x')); }), () => 0).catch(() => {});
  });
  await say('1'); await pass(60_000);
  expect(hook.turn).toBe(0);
  await act(async () => { end('four'); });
  expect(hook.turn).toBe(0);
  await act(async () => { fail(); });
  expect(hook.turn).toBe(1);
});

it('waits longer after a large read', async () => {
  await act(async () => { await hook.reading(Promise.resolve(20 * READ_BYTES), (n) => n); });
  await say('1'); await pass(19_000);
  expect(hook.turn).toBe(0);
  await pass(1_000);
  expect(hook.turn).toBe(1);
  await say('2'); await pass(READ_MS);
  expect(hook.turn).toBe(2);
});

it('reads at once when the agent ends its turn, also after a large read, but never two at a time', async () => {
  await act(async () => { await hook.reading(Promise.resolve(100 * READ_BYTES), (n) => n); });
  await say('1');
  expect(hook.turn).toBe(0);
  await say('1', 2);
  expect(hook.turn).toBe(1);
  let end = () => {};
  await act(async () => { void hook.reading(new Promise<void>((r) => { end = r; }), () => 100 * READ_BYTES); });
  await say('1', 3); await pass(60_000);
  expect(hook.turn).toBe(1);
  await act(async () => { end(); });
  expect(hook.turn).toBe(2);
});

it('hidden while a read is on its way: the read ends, nothing follows until the page is in view', async () => {
  let end = () => {};
  await act(async () => { void hook.reading(new Promise<void>((r) => { end = r; }), () => 0); });
  await page('hidden');
  await say('1', 2);
  await act(async () => { end(); });
  await pass(60_000);
  expect(hook.turn).toBe(0);
  await page('visible');
  expect(hook.turn).toBe(1);
});

it('lets go of a read that never ends, and then reads again for the sign that waited', async () => {
  await act(async () => { void hook.reading(new Promise<void>(() => {}), () => 0); });
  await pass(READ_MS);
  await say('1', 2);
  expect(hook.turn).toBe(0);
  await pass(READ_LOST_MS - READ_MS - 1);
  expect(hook.turn).toBe(0);
  await pass(1);
  expect(hook.turn).toBe(1);
  await say('2'); await pass(READ_MS);
  expect(hook.turn).toBe(2);
});
