// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { LIMIT_MS } from './net/reloadPage';
import { AWAY_WAITS, openWindow, type WindowState } from './windowStart';

const settle = () => vi.advanceTimersByTimeAsync(0);
const words = () => Promise.resolve();
const fails = () => Promise.reject(new TypeError('Failed to fetch dynamically imported module'));

describe('openWindow', () => {
  beforeEach(() => { vi.useFakeTimers(); vi.spyOn(console, 'error').mockImplementation(() => {}); });
  afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); });

  it('draws the window at once, and asks the hub nothing', async () => {
    const draw = vi.fn(), missing = vi.fn(), verify = vi.fn();
    openWindow(() => Promise.resolve('window'), draw, missing, words, verify);
    await settle();
    expect(draw.mock.calls).toEqual([['window']]);
    expect(missing).not.toHaveBeenCalled();
    expect(verify).not.toHaveBeenCalled();
  });

  it('a file lost once on the same build is asked for again, and nothing is said', async () => {
    const load = vi.fn<() => Promise<string>>().mockImplementationOnce(fails).mockResolvedValue('window');
    const draw = vi.fn(), missing = vi.fn();
    openWindow(load, draw, missing, words, () => Promise.resolve('same'));
    await settle();
    expect(draw).toHaveBeenCalledTimes(1);
    expect(missing).not.toHaveBeenCalled();
  });

  it('a hub that does not answer is away, never updated, and the window opens by itself when it is back', async () => {
    let back = false;
    const said: WindowState[] = [], draw = vi.fn();
    openWindow(() => (back ? Promise.resolve('window') : fails()), draw, (state) => said.push(state), words, () => Promise.resolve(back ? 'same' : 'unreachable'));
    await settle();
    expect(said).toEqual(['away']);
    await vi.advanceTimersByTimeAsync(AWAY_WAITS[0]);
    expect(said).toEqual(['away', 'away']);
    back = true;
    await vi.advanceTimersByTimeAsync(AWAY_WAITS[1]);
    expect(draw).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(300_000);
    window.dispatchEvent(new Event('online'));
    await settle();
    expect(draw).toHaveBeenCalledTimes(1);
  });

  it('asks less and less often, never while the page is hidden, and at once when it is seen again or the network is back', async () => {
    const load = vi.fn(fails), hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(false);
    openWindow(load, vi.fn(), vi.fn(), words, () => Promise.resolve('unreachable'));
    await settle();
    let tries = 1;
    for (const wait of [...AWAY_WAITS, AWAY_WAITS[3]]) {
      await vi.advanceTimersByTimeAsync(wait - 1);
      expect(load).toHaveBeenCalledTimes(tries);
      await vi.advanceTimersByTimeAsync(1);
      expect(load).toHaveBeenCalledTimes(++tries);
    }
    hidden.mockReturnValue(true);
    await vi.advanceTimersByTimeAsync(600_000);
    expect(load).toHaveBeenCalledTimes(tries);
    hidden.mockReturnValue(false);
    document.dispatchEvent(new Event('visibilitychange'));
    await settle();
    expect(load).toHaveBeenCalledTimes(++tries);
    window.dispatchEvent(new Event('online'));
    await settle();
    expect(load).toHaveBeenCalledTimes(++tries);
  });

  it('the network back while a try is under way starts one more as that one fails, without a wait, and a press does not', async () => {
    let fail = () => {}, again = () => {};
    const load = vi.fn(() => new Promise<string>((_, reject) => { fail = () => reject(new TypeError('Failed to fetch')); }));
    openWindow(load, vi.fn(), (_, press) => { again = press; }, words, () => Promise.resolve('unreachable'));
    window.dispatchEvent(new Event('online'));
    window.dispatchEvent(new Event('online'));
    fail();
    await settle();
    expect(load).toHaveBeenCalledTimes(2);
    again();
    fail();
    await settle();
    expect(load).toHaveBeenCalledTimes(2);
    // It took none of the growing waits: the first of them is next.
    await vi.advanceTimersByTimeAsync(AWAY_WAITS[0] - 1);
    expect(load).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(1);
    expect(load).toHaveBeenCalledTimes(3);
  });

  it('a page whose window is open, lost or updated listens no more', async () => {
    for (const [load, build] of [[() => Promise.resolve('window'), 'same'], [fails, 'same'], [fails, 'updated']] as const) {
      const tries = vi.fn<() => Promise<string>>(load);
      openWindow(tries, vi.fn(), vi.fn(), words, () => Promise.resolve(build));
      await settle();
      const before = tries.mock.calls.length;
      window.dispatchEvent(new Event('online'));
      await settle();
      expect(tries).toHaveBeenCalledTimes(before);
    }
  });

  it('a press tries at once, and two presses make one try', async () => {
    let back = false, again = () => {};
    const load = vi.fn(() => (back ? Promise.resolve('window') : fails())), draw = vi.fn();
    openWindow(load, draw, (_, press) => { again = press; }, words, () => Promise.resolve('unreachable'));
    await settle();
    expect(load).toHaveBeenCalledTimes(1);
    back = true;
    again(); again();
    await settle();
    expect(load).toHaveBeenCalledTimes(2);
    expect(draw).toHaveBeenCalledTimes(1);
  });

  it('another build is said as an update, and nothing is tried by itself', async () => {
    const said: WindowState[] = [], load = vi.fn(fails);
    openWindow(load, vi.fn(), (state) => said.push(state), words, () => Promise.resolve('updated'));
    await vi.advanceTimersByTimeAsync(300_000);
    expect(said).toEqual(['updated']);
    expect(load).toHaveBeenCalledTimes(1);
  });

  it('a window that does not come twice from a hub with the same build asks for a reload', async () => {
    const said: WindowState[] = [], load = vi.fn(fails);
    openWindow(load, vi.fn(), (state) => said.push(state), words, () => Promise.resolve('same'));
    await vi.advanceTimersByTimeAsync(300_000);
    expect(said).toEqual(['lost']);
    expect(load).toHaveBeenCalledTimes(2);
  });

  it('waits for the words of the chosen language, and not for ever', async () => {
    const said: WindowState[] = [];
    let come = () => {};
    openWindow(fails, vi.fn(), (state) => said.push(state), () => new Promise((resolve) => { come = resolve; }), () => Promise.resolve('same'));
    await settle();
    expect(said).toEqual([]);
    come();
    await settle();
    expect(said).toEqual(['lost']);
    openWindow(fails, vi.fn(), (state) => said.push(state), () => new Promise(() => {}), () => Promise.resolve('updated'));
    await vi.advanceTimersByTimeAsync(LIMIT_MS);
    expect(said).toEqual(['lost', 'updated']);
  });
});
