import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { releaseContext, REOPEN_MS, whenReleased } from './releaseContext';

beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { vi.useRealTimers(); });

const context = () => {
  const at = { drawn: false, lost: false };
  return { at, gl: { SYNC_GPU_COMMANDS_COMPLETE: 1, SYNC_STATUS: 2, SIGNALED: 3, flush: vi.fn(), deleteSync: vi.fn(), fenceSync: () => ({}),
    getSyncParameter: () => (at.drawn ? 3 : 4), isContextLost: () => at.lost } };
};

it('gives the context back once what was asked for is drawn, never while the page would wait for it (t-19515)', () => {
  const { at, gl } = context(), lose = vi.fn();
  releaseContext(gl, lose);
  expect(gl.flush).toHaveBeenCalledTimes(1);
  vi.advanceTimersByTime(15_000);
  expect(lose).not.toHaveBeenCalled();
  at.drawn = true;
  vi.advanceTimersByTime(100);
  expect(lose).toHaveBeenCalledTimes(1);
  expect(vi.getTimerCount()).toBe(0);
});

it('stops looking when the browser took the context itself', () => {
  const { at, gl } = context(), lose = vi.fn();
  const next = vi.fn();
  releaseContext(gl, lose);
  whenReleased(next);
  at.lost = true;
  vi.advanceTimersByTime(1000);
  expect(lose).not.toHaveBeenCalled();
  expect(next).toHaveBeenCalledTimes(1);
  expect(vi.getTimerCount()).toBe(0);
});

it('an Office opened again waits for the last one, one that left meanwhile does not start, and otherwise it starts at once', () => {
  const now = vi.fn(), next = vi.fn(), left = vi.fn();
  whenReleased(now);
  expect(now).toHaveBeenCalledTimes(1);
  const a = context(), b = context(), lose = vi.fn();
  releaseContext(a.gl, lose);
  releaseContext(b.gl, lose);
  whenReleased(next);
  whenReleased(left)();
  a.at.drawn = true;
  vi.advanceTimersByTime(500);
  expect(next).not.toHaveBeenCalled();
  b.at.drawn = true;
  vi.advanceTimersByTime(100);
  expect([lose, next, left].map((f) => f.mock.calls.length)).toEqual([2, 1, 0]);
});

it('opens all the same when the last drawing does not end, once', () => {
  const { at, gl } = context(), next = vi.fn();
  releaseContext(gl, vi.fn());
  whenReleased(next);
  vi.advanceTimersByTime(REOPEN_MS - 1);
  expect(next).not.toHaveBeenCalled();
  vi.advanceTimersByTime(1);
  at.drawn = true;
  vi.advanceTimersByTime(1000);
  expect(next).toHaveBeenCalledTimes(1);
  expect(vi.getTimerCount()).toBe(0);
});
