// @vitest-environment jsdom
// t-6575: the sign-in entry's own parts: when it draws the sign-in screen, when the window's chunk is fetched, and what it says when
// that chunk cannot be loaded.
import { describe, expect, it, vi } from 'vitest';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterPaint } from './net/afterPaint';
import { signInFirst, WindowMissing } from './signInRoot';

describe('signInFirst (t-6575)', () => {
  it('draws the sign-in screen from the entry only with no session, outside the demo, the gallery and the dev server', () => {
    expect(signInFirst('', false, false)).toBe(true);
    expect(signInFirst('#/', false, false)).toBe(true);
    expect(signInFirst('#code=abc', false, false)).toBe(true);
    expect(signInFirst('#/settings', false, false)).toBe(true);
    expect(signInFirst('', true, false)).toBe(false);
    expect(signInFirst('#/demo', false, false)).toBe(false);
    expect(signInFirst('#/gallery', false, false)).toBe(false);
    expect(signInFirst('#/gallery/settings', false, false)).toBe(false);
    expect(signInFirst('', false, true)).toBe(false);
  });
});

describe('afterPaint', () => {
  const timers = (idle: boolean) => {
    const frames: (() => void)[] = [];
    const w = {
      requestAnimationFrame: vi.fn((f: () => void) => { frames.push(f); return 3; }), cancelAnimationFrame: vi.fn(),
      setTimeout: vi.fn(() => 5), clearTimeout: vi.fn(),
      ...(idle ? { requestIdleCallback: vi.fn(() => 7), cancelIdleCallback: vi.fn() } : {}),
    };
    return { w, nextFrame: () => frames.shift()?.() };
  };
  it('waits for two frames, then for idle time; cancelled at any step', () => {
    const run = vi.fn();
    const { w, nextFrame } = timers(true);
    const cancel = afterPaint(run, w as never);
    nextFrame();
    expect(w.requestIdleCallback).not.toHaveBeenCalled();
    nextFrame();
    expect(w.requestIdleCallback).toHaveBeenCalledWith(run, { timeout: 2000 });
    cancel();
    expect(w.cancelIdleCallback).toHaveBeenCalledWith(7);
    const early = timers(true);
    afterPaint(run, early.w as never)();
    expect(early.w.cancelAnimationFrame).toHaveBeenCalledWith(3);
  });
  it('uses a short timer after the frame where there is no idle callback (WebKit)', () => {
    const run = vi.fn();
    const { w, nextFrame } = timers(false);
    const cancel = afterPaint(run, w as never);
    nextFrame();
    nextFrame();
    expect(w.setTimeout).toHaveBeenCalledWith(run, 200);
    cancel();
    expect(w.clearTimeout).toHaveBeenCalledWith(5);
  });
});

describe('WindowMissing', () => {
  it.each([
    ['updated', 'Agora was updated. Reload to continue.', 'Reload'],
    ['away', 'Cannot reach your Agora. Retrying…', 'Retry now'],
    ['lost', 'Something in this window went wrong', 'Reload'],
  ] as const)('%s: says what is so, with the button that helps', (state, words, label) => {
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    const reload = vi.fn(), again = vi.fn();
    act(() => root.render(<WindowMissing state={state} again={again} reload={reload} />));
    expect(host.querySelector('[role=alert]')?.textContent).toContain(words);
    if (state !== 'updated') expect(host.textContent).not.toContain('updated');
    const button = host.querySelector('button');
    expect(button?.textContent).toBe(label);
    act(() => button?.click());
    expect([reload.mock.calls.length, again.mock.calls.length]).toEqual(state === 'away' ? [0, 1] : [1, 0]);
    act(() => root.unmount());
    host.remove();
  });
});
