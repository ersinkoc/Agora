import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { releaseContext } from './releaseContext';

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
  releaseContext(gl, lose);
  at.lost = true;
  vi.advanceTimersByTime(1000);
  expect(lose).not.toHaveBeenCalled();
  expect(vi.getTimerCount()).toBe(0);
});
