// @vitest-environment jsdom
// t-2935: an agent pane's header chips leave the row, least needed first, when it has no room, and one "+N" menu names them.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { ChipStrip, chipsRoom, chipsToCut } from './ChipStrip';

const w = (key: string, width: number) => ({ key, width });

describe('chipsToCut', () => {
  const order = ['account', 'shared', 'model', 'unread'];
  it('cuts nothing when every chip fits, gaps included', () => {
    expect([...chipsToCut([w('model', 100), w('shared', 80), w('account', 60)], order, 100 + 80 + 60 + 2 * 6, 6, 30)]).toEqual([]);
  });

  it('cuts the least needed first, until the rest and the +N chip fit', () => {
    // 100 + 80 + 60 + 2 gaps = 252 > 240: the account leaves; 100 + 80 + "+N" 30 + 2 gaps = 222 fits.
    expect([...chipsToCut([w('model', 100), w('shared', 80), w('account', 60)], order, 240, 6, 30)]).toEqual(['account']);
    // 222 > 200: the shared chip leaves too; 100 + 30 + 1 gap = 136 fits.
    expect([...chipsToCut([w('model', 100), w('shared', 80), w('account', 60)], order, 200, 6, 30)]).toEqual(['account', 'shared']);
  });

  it('skips a chip that is not drawn, and never cuts one it is not told it may', () => {
    expect([...chipsToCut([w('model', 100), w('account', 0), w('no-ask', 90)], order, 150, 6, 30)]).toEqual(['model']);
    expect([...chipsToCut([w('no-ask', 300)], order, 100, 6, 30)]).toEqual([]);
  });

  it('cuts every chip it may when even one does not fit, leaving only +N', () => {
    expect([...chipsToCut([w('model', 100), w('unread', 60)], order, 20, 6, 30)]).toEqual(['model', 'unread']);
  });
});

describe('chipsRoom (t-16226)', () => {
  const w = [{ key: 'no-ask', width: 31 }, { key: 'confined', width: 110 }, { key: 'model', width: 80 }, { key: 'none', width: 0 }];
  it('asks for the chips that never leave, the last one that may, and "+N"', () => {
    expect(chipsRoom(w, ['model', 'confined'], 300, 0, 33)).toBe(31 + 110 + 33);
    expect(chipsRoom(w, ['model', 'confined'], 150, 0, 33)).toBe(31 + 33);
  });
  it('asks for no "+N" when nothing else is there, and for nothing when no chip is', () => {
    expect(chipsRoom(w.slice(0, 2), ['confined'], 300, 0, 33)).toBe(141);
    expect(chipsRoom([], ['confined'], 300, 0, 33)).toBe(0);
  });
});

describe('ChipStrip', () => {
  let host: HTMLDivElement;
  let root: Root;
  beforeEach(() => { host = document.createElement('div'); document.body.appendChild(host); root = createRoot(host); });
  afterEach(() => { act(() => root.unmount()); host.remove(); });

  it('draws each chip in its order, hides an empty slot and shows no +N while nothing is cut', () => {
    act(() => root.render(<ChipStrip cutFirst={['b']} slots={[
      { key: 'a', node: <span data-x="a">A</span> },
      { key: 'none', node: null },
      { key: 'b', node: <button type="button" data-x="b">B</button> },
    ]} />));
    const slots = [...host.querySelectorAll<HTMLElement>('[data-chip-slot]')];
    expect(slots.map((s) => s.dataset.chipSlot)).toEqual(['a', 'none', 'b']);
    expect(slots[1]?.childElementCount).toBe(0);
    expect(slots[1]?.className).toContain('empty:hidden');
    expect(host.querySelector('[data-chip-cut]')).toBeNull();
    expect(host.querySelector('[data-chip-more]')).toBeNull();
  });

  it('moves a chip that has no room out of the row and names it in the +N menu, which runs a chip that is a button', () => {
    // jsdom lays nothing out: give the row 50 px and each chip 40, so only one fits beside "+N" (unmeasured, 0 wide).
    const width = (el: HTMLElement) => (el.dataset.chipSlot ? 40 : 0);
    const off = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetWidth');
    const client = Object.getOwnPropertyDescriptor(Element.prototype, 'clientWidth');
    Object.defineProperty(HTMLElement.prototype, 'offsetWidth', { configurable: true, get() { return width(this as HTMLElement); } });
    Object.defineProperty(Element.prototype, 'clientWidth', { configurable: true, get() { return (this as HTMLElement).dataset?.chipStrip !== undefined ? 50 : 0; } });
    let clicked = 0;
    try {
      act(() => root.render(<ChipStrip cutFirst={['b', 'a']} slots={[
        { key: 'a', node: <span aria-label="Model A">A</span> },
        { key: 'b', node: <button type="button" onClick={() => { clicked += 1; }}>2 unread</button> },
      ]} />));
      const cut = host.querySelector<HTMLElement>('[data-chip-cut]');
      expect(cut?.dataset.chipSlot).toBe('b');
      expect(cut?.getAttribute('aria-hidden')).toBe('true');
      expect(cut?.className).toContain('invisible');
      const more = host.querySelector<HTMLElement>('[data-chip-more] button');
      expect(more?.textContent).toBe('+1');
      expect(more?.getAttribute('aria-label')).toBe('1 more detail about this agent');
      act(() => more?.click());
      const row = [...document.querySelectorAll<HTMLElement>('[role^=menuitem]')].find((x) => x.textContent?.includes('2 unread'));
      expect(row).toBeDefined();
      act(() => row?.click());
      expect(clicked).toBe(1);
    } finally {
      if (off) Object.defineProperty(HTMLElement.prototype, 'offsetWidth', off);
      if (client) Object.defineProperty(Element.prototype, 'clientWidth', client);
    }
  });

  it('measures a chip that left at its own width, so one wider than the row stays out instead of coming back forever', () => {
    // As a browser lays it out: a 187 px chip in a 124 px row; out of the row (absolute) it is no wider than the row unless it is laid
    // out at its own width (w-max). Measured at 124 it would fit, come back at 187, leave again, … (React #185, t-3703 S5).
    const width = (el: HTMLElement) => {
      if (!el.dataset.chipSlot) return 0;
      const out = el.className.includes('absolute') && !el.className.includes('w-max');
      return out ? 124 : 187;
    };
    const off = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetWidth');
    const client = Object.getOwnPropertyDescriptor(Element.prototype, 'clientWidth');
    Object.defineProperty(HTMLElement.prototype, 'offsetWidth', { configurable: true, get() { return width(this as HTMLElement); } });
    Object.defineProperty(Element.prototype, 'clientWidth', { configurable: true, get() { return (this as HTMLElement).dataset?.chipStrip !== undefined ? 124 : 0; } });
    try {
      act(() => root.render(<ChipStrip cutFirst={['confined']} slots={[{ key: 'confined', node: <span>Not confined · restart to apply</span> }]} />));
      act(() => root.render(<ChipStrip cutFirst={['confined']} slots={[{ key: 'confined', node: <span>Not confined · restart to apply</span> }]} />));
      expect(host.querySelector<HTMLElement>('[data-chip-cut]')?.dataset.chipSlot).toBe('confined');
      expect(host.querySelector('[data-chip-more] button')?.textContent).toBe('+1');
    } finally {
      if (off) Object.defineProperty(HTMLElement.prototype, 'offsetWidth', off);
      if (client) Object.defineProperty(Element.prototype, 'clientWidth', client);
    }
  });
});
