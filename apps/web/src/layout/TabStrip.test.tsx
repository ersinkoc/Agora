// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { TabStrip, type StripTab } from './TabStrip';
import { readStyles } from '../design/readStyles';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// t-2276: jsdom has no layout, so this test lays the strip out the way the browser did when the window went blank (a tabs group beside
// another pane, 1150 to 1260 px wide): the group's row is 202 px, the "more" button takes 28 of it, and below 11rem (176 px) the size
// container `tab-strip` lets the tabs give up their floors (app.css). Which element is that size container comes from the real app.css,
// so the test follows the stylesheet: when the container was the strip itself, the button's coming and going moved it across 11rem, the
// tabs' floors flipped with it, and the strip measured itself forever (React #185, a blank window on every load).
const css = readStyles();
const containerSelector = /([^{}\n]+)\{\s*container:\s*tab-strip\s*\/\s*inline-size/.exec(css)?.[1]?.trim() ?? '';
const ROW = 202;
const MORE = 28;
const FLOOR_LIMIT = 176;
const ACTIVE = 124;
const OTHER = 140;
const OTHER_FLOOR = 124;

const proto = HTMLElement.prototype;
const saved = {
  rect: proto.getBoundingClientRect,
  cw: Object.getOwnPropertyDescriptor(Element.prototype, 'clientWidth'),
  sw: Object.getOwnPropertyDescriptor(Element.prototype, 'scrollWidth'),
  style: window.getComputedStyle,
};

const strip = () => document.querySelector<HTMLElement>('.tab-strip');
const more = () => !!strip()?.parentElement?.querySelector('[aria-haspopup=menu]');
const stripWidth = () => ROW - (more() ? MORE : 0);
const containerWidth = () => {
  const s = strip();
  const box = s && containerSelector ? s.closest<HTMLElement>(containerSelector) : null;
  return box && box !== s ? ROW : stripWidth();
};
const otherFloor = () => (containerWidth() < FLOOR_LIMIT ? 0 : OTHER_FLOOR);
// The tabs' widths as the flex row gives them: since t-4664 a tab never shrinks to fit (app.css `.tab-strip .ide-tab`), so each keeps its
// whole name and the strip scrolls; the floors below stay what the stylesheet would report.
const widths = () => ({ active: ACTIVE, other: OTHER });
const span = (id: string) => {
  const w = widths();
  return id === 'tab-a' ? { left: 0, width: w.active } : { left: w.active, width: w.other };
};

let host: HTMLElement;
let root: Root;
let renders = 0;

beforeEach(() => {
  setLanguage('en');
  renders = 0;
  proto.getBoundingClientRect = function (this: HTMLElement) {
    if (this.classList.contains('tab-strip')) return { left: 0, right: stripWidth(), top: 0, bottom: 36, width: stripWidth(), height: 36, x: 0, y: 0, toJSON() {} } as DOMRect;
    if (this.id === 'tab-a' || this.id === 'tab-b') {
      const s = span(this.id);
      return { left: s.left, right: s.left + s.width, top: 0, bottom: 36, width: s.width, height: 36, x: s.left, y: 0, toJSON() {} } as DOMRect;
    }
    return { left: 0, right: 0, top: 0, bottom: 0, width: 0, height: 0, x: 0, y: 0, toJSON() {} } as DOMRect;
  };
  Object.defineProperty(Element.prototype, 'clientWidth', { configurable: true, get(this: Element) { return this.classList.contains('tab-strip') ? stripWidth() : 0; } });
  Object.defineProperty(Element.prototype, 'scrollWidth', { configurable: true, get(this: Element) { if (!this.classList.contains('tab-strip')) return 0; const w = widths(); return Math.max(stripWidth(), w.active + w.other); } });
  window.getComputedStyle = ((el: Element) => {
    const real = saved.style.call(window, el);
    if (el.id !== 'tab-a' && el.id !== 'tab-b') return real;
    const floor = el.id === 'tab-a' ? ACTIVE : otherFloor();
    return { ...real, minWidth: floor ? `${floor}px` : 'auto' } as CSSStyleDeclaration;
  }) as typeof window.getComputedStyle;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  proto.getBoundingClientRect = saved.rect;
  if (saved.cw) Object.defineProperty(Element.prototype, 'clientWidth', saved.cw);
  if (saved.sw) Object.defineProperty(Element.prototype, 'scrollWidth', saved.sw);
  window.getComputedStyle = saved.style;
});

const tabs: StripTab[] = [{ id: 'a', label: 'Preview', active: true }, { id: 'b', label: 'shell', active: false }];

function Strip() {
  renders += 1;
  return (
    <TabStrip tabs={tabs} onPick={() => {}}>
      {tabs.map((x) => <div key={x.id} id={`tab-${x.id}`} role="tab" aria-selected={x.active} className="ide-tab">{x.label}</div>)}
    </TabStrip>
  );
}

it('accepts a third measurement change when the tabs then settle', () => {
  const rect = proto.getBoundingClientRect;
  let measures = 0;
  proto.getBoundingClientRect = function () {
    const box = rect.call(this);
    if (this.id === 'tab-b' && ++measures === 2) return { ...box, right: stripWidth() };
    return box;
  };
  const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
  try {
    act(() => root.render(<Strip />));
    expect(more()).toBe(true);
    expect(host.querySelector('#tab-b')?.hasAttribute('data-cut')).toBe(true);
    expect(warn).not.toHaveBeenCalled();
  } finally {
    warn.mockRestore();
  }
});

it('leaves every tab scrollable when the button flips on every measure, then recovers on a later resize', async () => {
  const rect = proto.getBoundingClientRect;
  let oscillate = true;
  proto.getBoundingClientRect = function () {
    const box = rect.call(this);
    // The second tab fits only while the button is present. Every change asks React to undo it.
    // Give the later resize an observable change even with More absent.
    if (!oscillate && this.classList.contains('tab-strip')) return { ...box, width: box.width + 10, right: box.right + 10 };
    if (this.id === 'tab-b' && oscillate && more()) return { ...box, right: stripWidth() };
    return box;
  };
  const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
  try {
    for (let i = 0; i < 2; i++) {
      act(() => root.render(<Strip />));
      expect(more()).toBe(false);
      expect(host.querySelectorAll('[role=tab]:not([data-cut])')).toHaveLength(2);
      await Promise.resolve();
    }
    expect(warn).toHaveBeenCalledTimes(1);
    oscillate = false;
    act(() => root.render(<Strip />));
    expect(more()).toBe(true);
    expect(host.querySelector('#tab-b')?.hasAttribute('data-cut')).toBe(true);
  } finally {
    warn.mockRestore();
  }
});

describe('the tab strip at a width where its "more" button decides whether the tabs fit', () => {
  it('measures itself to one answer and keeps the tabs on screen', () => {
    expect(containerSelector, 'app.css names the tab-strip size container').not.toBe('');
    // Before the fix this throws React's "Maximum update depth exceeded" (#185): the window went blank.
    act(() => root.render(<Strip />));
    expect(document.querySelectorAll('[role=tab]')).toHaveLength(2);
    // One answer: the tabs do not fit, so the strip keeps its "more" button and the cut-off tab is in it.
    expect(more()).toBe(true);
    // And it stays: measuring again (a scroll, a resize) changes nothing and renders nothing new.
    const before = renders;
    act(() => { strip()?.dispatchEvent(new Event('scroll')); });
    expect(more()).toBe(true);
    expect(renders).toBe(before);
  });

  // t-3977 (the pane strip): the "more" button says how many tabs it holds, as "+N", beside its chevron.
  it('says how many tabs are out of sight', () => {
    act(() => root.render(<Strip />));
    const button = strip()?.parentElement?.querySelector('[aria-haspopup=menu]');
    expect(button?.textContent).toBe('+1');
  });
});

// t-12201: a window turning into the phone layout with an agent's pane open drew that pane's tab row at 0 px for a moment. The tab reached
// 13 px past the strip, so the "more" button came; then the button's 44 px were counted as room the strip got back, though a 0 px row gave
// the strip none, so the button went; and so on, on every render, until React's #185 left the page blank. Laid out as the browser had it.
describe('the tab strip in a row with no room at all', () => {
  const MORE_BOX = 44;
  const rect = (left: number, width: number) => ({ left, right: left + width, top: 0, bottom: 36, width, height: 36, x: left, y: 0, toJSON() {} }) as DOMRect;
  beforeEach(() => {
    proto.getBoundingClientRect = function (this: HTMLElement) {
      if (this.classList.contains('tab-row')) return rect(284, 0);
      if (this.classList.contains('tab-strip')) return rect(284, 0);
      if (this.id === 'tab-p') return rect(284, 13);
      if (this.classList.contains('flex-none') && this.querySelector('[aria-haspopup=menu]')) return rect(284, MORE_BOX);
      return rect(0, 0);
    };
    Object.defineProperty(Element.prototype, 'clientWidth', { configurable: true, get() { return 0; } });
    Object.defineProperty(Element.prototype, 'scrollWidth', { configurable: true, get(this: Element) { return this.classList.contains('tab-strip') ? 13 : 0; } });
  });
  const one: StripTab[] = [{ id: 'p', label: 'fake-rich', active: true }];
  function Row() {
    renders += 1;
    return <TabStrip tabs={one} onPick={() => {}}><div id="tab-p" role="tab" aria-selected className="ide-tab">fake-rich</div></TabStrip>;
  }

  it('measures itself to one answer: the button stays, as the tab is out of view, and nothing renders again', () => {
    // Before the fix this throws React's "Maximum update depth exceeded" (#185).
    act(() => root.render(<Row />));
    expect(more()).toBe(true);
    const before = renders;
    act(() => { strip()?.dispatchEvent(new Event('scroll')); });
    expect(more()).toBe(true);
    expect(renders).toBe(before);
  });
});

// t-4664, kept by t-12201's change: in a row with room, the button's width is room the strip gets back when it goes. A row of 202 px whose
// two tabs (90 + 100 px) fit it whole, but not beside the 28 px button, drops the button once the third tab is closed. With something
// else in the row (`trailing`), only what that leaves counts.
describe('the tab strip in a row that has room for its tabs once the "more" button goes', () => {
  let ROW_W = 202;
  let TRAIL = 0;
  let shrink = 0;
  const trail = () => TRAIL - (more() ? shrink : 0);
  const BUTTON = 28;
  const rect = (left: number, width: number) => ({ left, right: left + width, top: 0, bottom: 36, width, height: 36, x: left, y: 0, toJSON() {} }) as DOMRect;
  let widthsOf: Record<string, number> = {};
  const shown = () => [...document.querySelectorAll<HTMLElement>('.tab-strip [role=tab]')].map((n) => n.id);
  const stripW = () => Math.max(0, ROW_W - trail() - (more() ? BUTTON : 0));
  const total = () => shown().reduce((sum, id) => sum + (widthsOf[id] ?? 0), 0);
  beforeEach(() => {
    ROW_W = 202;
    TRAIL = 0;
    shrink = 0;
    widthsOf = { 'tab-p': 90, 'tab-q': 100, 'tab-r': 120 };
    proto.getBoundingClientRect = function (this: HTMLElement) {
      if (this.classList.contains('tab-row')) return rect(0, ROW_W);
      if (this.id === 'trail') return rect(ROW_W - trail(), trail());
      if (this.classList.contains('tab-strip')) return rect(0, stripW());
      const at = shown().indexOf(this.id);
      if (at >= 0) return rect(shown().slice(0, at).reduce((sum, id) => sum + (widthsOf[id] ?? 0), 0), widthsOf[this.id] ?? 0);
      if (this.classList.contains('flex-none') && this.querySelector('[aria-haspopup=menu]')) return rect(stripW(), BUTTON);
      return rect(0, 0);
    };
    Object.defineProperty(Element.prototype, 'clientWidth', { configurable: true, get(this: Element) { return this.classList.contains('tab-strip') ? stripW() : 0; } });
    Object.defineProperty(Element.prototype, 'scrollWidth', { configurable: true, get(this: Element) { return this.classList.contains('tab-strip') ? Math.max(stripW(), total()) : 0; } });
  });
  function Row({ ids, state }: { ids: string[]; state?: StripTab['state'] }) {
    const list: StripTab[] = ids.map((id, i) => ({ id, label: id, active: i === 0, state }));
    return <TabStrip tabs={list} onPick={() => {}} trailing={TRAIL ? <span id="trail" /> : undefined}>{list.map((x) => <div key={x.id} id={`tab-${x.id}`} role="tab" aria-selected={x.active} className="ide-tab">{x.label}</div>)}</TabStrip>;
  }
  // t-12431: even the room left by a trailing control can change when More appears.
  it.each([[0, 100], [10, 100], [0.4, 100], [0, 70]])(
    'keeps the row scrollable when More shrinks the trailing control by %s px and the second tab to %s px',
    async (delta, narrow) => {
      ROW_W = 222;
      TRAIL = 20;
      shrink = delta;
      let sawMore = false;
      widthsOf = { 'tab-p': 90, get 'tab-q'() {
        if (more()) sawMore = true;
        return more() ? narrow : 120;
      } };
      const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
      try {
        act(() => root.render(<Row ids={['p', 'q']} />));
        expect(sawMore).toBe(true);
        expect(more()).toBe(false);
        expect(host.querySelectorAll('[role=tab]:not([data-cut])')).toHaveLength(2);
        await Promise.resolve();
        sawMore = false;
        act(() => root.render(<Row ids={['p', 'q']} state="working" />));
        expect(more()).toBe(false);
        expect(host.querySelector('[data-cut]')).toBeNull();
        expect(warn).toHaveBeenCalledTimes(1);
        expect(sawMore).toBe(false);
        await Promise.resolve();
        ROW_W = 260;
        act(() => root.render(<Row ids={['p', 'q']} />));
        expect(more()).toBe(false);
        ROW_W = 160;
        act(() => root.render(<Row ids={['p', 'q']} />));
        expect(more()).toBe(true);
        expect(host.querySelector('#tab-q')?.hasAttribute('data-cut')).toBe(true);
        act(() => root.render(<Row ids={['p']} />));
        expect(more()).toBe(false);
      } finally {
        warn.mockRestore();
      }
    },
  );

  it('keeps the button while a tab is out of view, and drops it when the tabs fit the row without it', () => {
    act(() => root.render(<Row ids={['p', 'q', 'r']} />));
    expect(more()).toBe(true);
    act(() => root.render(<Row ids={['p', 'q']} />));
    expect(more()).toBe(false);
  });

  it('counts only the room the button took: a 60 px row with 30 px beside it leaves a 20 px tab room once the button goes', () => {
    ROW_W = 60;
    TRAIL = 30;
    widthsOf = { 'tab-p': 20, 'tab-q': 20 };
    act(() => root.render(<Row ids={['p', 'q']} />));
    expect(more()).toBe(true);
    act(() => root.render(<Row ids={['p']} />));
    expect(more()).toBe(false);
  });

  it('keeps the button when what it took would not fit the tab: a 60 px row with 45 px beside it and a 20 px tab', () => {
    // The button (28 px) took only the 15 px the row had left; counting all 28 would let it go with the tab still out of view.
    ROW_W = 60;
    TRAIL = 45;
    widthsOf = { 'tab-p': 20 };
    act(() => root.render(<Row ids={['p']} />));
    expect(more()).toBe(true);
  });
});
