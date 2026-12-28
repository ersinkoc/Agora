// @vitest-environment jsdom
// t-15604: the press on Reload asks for the page's files past every cache before it reloads, once, and is never held for long.
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { askAnew, LIMIT_MS, pageFiles } from './reloadPage';

const origin = window.location.origin;
beforeEach(() => {
  document.head.innerHTML = '<link rel="modulepreload" href="/assets/boardProject-1.js"><link rel="modulepreload" href="/assets/boardProject-1.js">'
    + '<link rel="stylesheet" href="/assets/index-1.css"><link rel="icon" href="/icon.svg"><link rel="modulepreload" href="https://other.example/assets/a.js">';
});
afterEach(() => { document.head.innerHTML = ''; vi.unstubAllGlobals(); vi.useRealTimers(); });

it('names the page\'s own built files, each once', () => {
  expect(pageFiles()).toEqual([`${origin}/assets/boardProject-1.js`, `${origin}/assets/index-1.css`]);
});

it('asks for each past the cache, and goes on when all have answered, a refused one too', async () => {
  const asked: unknown[][] = [];
  vi.stubGlobal('fetch', async (...a: unknown[]) => { asked.push(a); if (String(a[0]).endsWith('.css')) throw new Error('away'); return new Response('x', { status: 404 }); });
  const then = vi.fn();
  askAnew(then);
  expect(then).not.toHaveBeenCalled();
  await vi.waitFor(() => expect(then).toHaveBeenCalledTimes(1));
  expect(asked).toEqual([[`${origin}/assets/boardProject-1.js`, { cache: 'reload' }], [`${origin}/assets/index-1.css`, { cache: 'reload' }]]);
});

it('does not wait for a network that does not answer longer than its limit, and goes on once', async () => {
  vi.useFakeTimers();
  vi.stubGlobal('fetch', () => new Promise(() => {}));
  const then = vi.fn();
  askAnew(then);
  await vi.advanceTimersByTimeAsync(LIMIT_MS - 1);
  expect(then).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(LIMIT_MS);
  expect(then).toHaveBeenCalledTimes(1);
});

it('goes on at once where there is nothing to ask for', () => {
  const then = vi.fn();
  askAnew(then, []);
  expect(then).toHaveBeenCalledTimes(1);
});
