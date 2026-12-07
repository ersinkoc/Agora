// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { TabStrip, type StripTab } from './TabStrip';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// t-2276: jsdom has no layout, so this test lays the strip out the way the browser did when the window went blank (a tabs group beside
// another pane, 1150 to 1260 px wide): the group's row is 202 px, the "more" button takes 28 of it, and below 11rem (176 px) the size
// container `tab-strip` lets the tabs give up their floors (app.css). Which element is that size container comes from the real app.css,
// so the test follows the stylesheet: when the container was the strip itself, the button's coming and going moved it across 11rem, the
// tabs' floors flipped with it, and the strip measured itself forever (React #185, a blank window on every load).
const css = readFileSync('src/design/app.css', 'utf8');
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
// The tabs' widths as the flex row gives them: whole names when crowded, else the other tab shrinks to its floor at most.
const widths = () => {
  const crowded = strip()?.hasAttribute('data-crowded');
  return { active: ACTIVE, other: crowded ? OTHER : Math.max(otherFloor(), Math.min(OTHER, stripWidth() - ACTIVE)) };
};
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

describe('the tab strip at a width where its "more" button decides whether the tabs fit', () => {
  it('measures itself to one answer and keeps the tabs on screen', () => {
    expect(containerSelector, 'app.css names the tab-strip size container').not.toBe('');
    // Before the fix this throws React's "Maximum update depth exceeded" (#185): the window went blank.
    act(() => root.render(<Strip />));
    expect(document.querySelectorAll('[role=tab]')).toHaveLength(2);
    // One answer: the tabs do not fit, so the strip keeps its "more" button and the cut-off tab is in it.
    expect(more()).toBe(true);
    expect(strip()?.hasAttribute('data-crowded')).toBe(true);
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
