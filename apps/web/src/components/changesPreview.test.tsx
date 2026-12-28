// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { ChangesView, columnsOf } from './ChangesView';

vi.mock('../highlight/hl', () => ({ highlight: (text: string) => text }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };
HTMLElement.prototype.scrollIntoView = () => {};

/** `lines` lines rewritten, in `hunks` equal hunks. */
const rewritten = (lines: number, hunks = 1, first = 'old 1') => {
  const each = lines / hunks;
  const out = ['diff --git a/big.ts b/big.ts', '--- a/big.ts', '+++ b/big.ts'];
  for (let h = 0; h < hunks; h++) {
    const from = h * (each + 10) + 1;
    out.push(`@@ -${from},${each} +${from},${each} @@`);
    for (let i = 0; i < each; i++) out.push(h + i === 0 ? `-${first}` : `-old ${from + i}`);
    for (let i = 0; i < each; i++) out.push(`+new ${from + i}`);
  }
  return `${out.join('\n')}\n`;
};

describe('a long diff before and after Show all (t-16092)', () => {
  let host: HTMLDivElement;
  let root: Root;
  const open = async (diff: string) => {
    const load = () => Promise.resolve(diff);
    await act(async () => { root.render(<ChangesView load={load} />); });
  };
  const button = (label: RegExp) => [...host.querySelectorAll('button')].find((b) => label.test(b.textContent ?? ''))!;
  const parts = () => [...host.querySelectorAll<HTMLElement>('[data-part]')];
  const scroller = () => host.querySelector<HTMLElement>('[data-scroller]')!;
  beforeEach(() => {
    vi.useFakeTimers();
    setLanguage('en');
    localStorage.clear();
    host = document.createElement('div');
    document.body.append(host);
    root = createRoot(host);
  });
  afterEach(() => {
    act(() => root.unmount());
    host.remove();
    vi.useRealTimers();
  });

  it('draws every row of the preview, in groups whose height is known before they are laid out', async () => {
    await open(rewritten(2000, 40));
    expect(scroller().textContent).toContain('old 1');
    // Each of the 40 hunks is a heading, 100 lines and the gap after them: 3000 rows are 29 of these, a heading and 41 lines.
    expect(scroller().querySelectorAll('.grid')).toHaveLength(2941);
    const heights = parts().map((p) => p.style.containIntrinsicBlockSize);
    expect(heights.slice(0, 2)).toEqual(['auto 125.25rem', 'auto 1.25rem']);
  });

  it('is as wide as its widest line is drawn, before that line is laid out', async () => {
    expect(columnsOf('─'.repeat(60))).toBe(60);
    expect(columnsOf('— … “a” → ·')).toBe(11);
    expect(columnsOf('漢字かな한글ＡＢ')).toBe(16);
    expect(columnsOf('ok 🚀')).toBe(5);
    expect(columnsOf('e\u0301')).toBe(1);
    expect(columnsOf('a\tb\t\tc')).toBe(13);
    // A hidden character is drawn as its escape.
    await open(rewritten(2000, 1, `${'─'.repeat(60)}\u202e`));
    expect(scroller().textContent).toContain('─\\u{202e}');
    // 60 and 8 columns of text, and two columns of line numbers, 4 each.
    expect(scroller().querySelector<HTMLElement>('[data-wrap]')!.style.minWidth).toContain('76ch');
  });

  it('leaves a short diff and a wrapped one as they were', async () => {
    await open(rewritten(200));
    expect(parts()).toHaveLength(0);
    act(() => root.unmount());
    root = createRoot(host);
    await open(rewritten(2000));
    expect(parts().length).toBeGreaterThan(0);
    await act(async () => { button(/^Wrap lines$/).click(); });
    expect(parts()).toHaveLength(0);
    expect(scroller().querySelectorAll('.grid')).toHaveLength(2999);
  });

  it('puts the preview out of sight at once and takes it away a few groups at a time', async () => {
    await open(rewritten(2000));
    const before = parts();
    expect(before).toHaveLength(30);
    await act(async () => { button(/^Show all/).click(); });
    expect(host.querySelector('[data-windowed]')).not.toBeNull();
    const kept = parts();
    expect(kept).toEqual(before); // the same elements: nothing is drawn again
    expect(kept[0]!.closest('[inert]')).not.toBeNull();
    let steps = 0;
    while (parts().length && steps < 100) {
      const now = parts().length;
      await act(async () => { vi.advanceTimersToNextTimer(); });
      expect(now - parts().length).toBeLessThanOrEqual(3);
      steps++;
    }
    expect(steps).toBeGreaterThanOrEqual(10);
    expect(host.querySelector('[inert]')).toBeNull();
    expect(host.querySelector('[data-windowed]')).not.toBeNull();
  });

  it('keeps the keys in the diff when the pressed button had them, and only then', async () => {
    await open(rewritten(2000));
    expect(scroller().getAttribute('aria-label')).toBe('big.ts');
    const show = button(/^Show all/);
    show.focus();
    await act(async () => { show.click(); });
    expect(document.activeElement).toBe(scroller());
    expect(scroller().tabIndex).toBe(0); // Tab leads on from it, in a dialog too
    act(() => root.unmount());
    root = createRoot(host);
    await open(rewritten(2000));
    const list = host.querySelector<HTMLElement>('[role=listbox]')!;
    list.focus();
    await act(async () => { button(/^Show all/).click(); });
    expect(document.activeElement).toBe(list);
  });
});
