// @vitest-environment jsdom
// t-10970: a terminal's character widths are measured in one layout (widthCache.ts). This runs the real xterm, whose width cache is a
// private object: if an xterm update moves or reshapes it, the first two tests fail here instead of the window silently measuring each
// character alone again. jsdom lays nothing out, so `offsetWidth` is given here: 8 px a plain character, 9 a bold one.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { Terminal } from '@xterm/xterm';
import { FILLED, REPEAT, fillWidths, MAX_SHARED, forgetSharedWidths, keepWidthsMeasured, widthCacheOf, type WidthCache } from './widthCache';

const FLAT_UNSET = -9999; // xterm's marker for a width not measured yet

let reads: number;
let laidOut: number[]; // the measuring container's child count at each read
let width: (el: HTMLElement) => number;
let term: Terminal;
let host: HTMLElement;

beforeEach(() => {
  forgetSharedWidths();
  reads = 0;
  laidOut = [];
  width = (el) => (el.textContent ?? '').length * (el.style.fontWeight === 'bold' ? 9 : 8);
  Object.defineProperty(HTMLElement.prototype, 'offsetWidth', {
    configurable: true,
    get(this: HTMLElement) {
      if (!this.classList.contains('xterm-char-measure-element')) return 0;
      reads++;
      laidOut.push(this.parentElement?.childElementCount ?? 0);
      return width(this);
    },
  });
  // jsdom has no matchMedia; xterm only listens to it for pixel-ratio changes.
  Object.defineProperty(window, 'matchMedia', { configurable: true, value: () => ({ matches: false, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {} }) });
  host = document.createElement('div');
  document.body.append(host);
  term = new Terminal();
  term.open(host);
});

afterEach(() => {
  term.dispose();
  host.remove();
  Reflect.deleteProperty(HTMLElement.prototype, 'offsetWidth');
  Reflect.deleteProperty(window, 'matchMedia');
});

const cacheOf = (): WidthCache => {
  const cache = widthCacheOf(term);
  if (!cache) throw new Error('xterm has no width cache where widthCache.ts looks for it');
  return cache;
};

it('is written against xterm 6.0.0: an update must check the private width cache again', () => {
  const pkg = JSON.parse(readFileSync(join(__dirname, '../../node_modules/@xterm/xterm/package.json'), 'utf8')) as { version: string };
  expect(pkg.version, 'widthCache.ts reads xterm 6.0.0 private fields; check WidthCache.ts of the new version, then update this').toBe('6.0.0');
});

it("finds the DOM renderer's width cache, with the fields it fills", () => {
  const cache = cacheOf();
  expect(cache._flat).toBeInstanceOf(Float32Array);
  expect(cache._holey).toBeInstanceOf(Map);
  expect(cache._measureElements).toHaveLength(4);
  expect(cache._container.classList.contains('xterm-width-cache-measure-container')).toBe(true);
  // xterm itself still measures through the same entry point the filled widths are found by.
  expect(typeof (cache as unknown as { get: unknown }).get).toBe('function');
});

it('measures every character at once, after one layout, and xterm then finds them without measuring', () => {
  const cache = cacheOf();
  const opened = reads; // xterm's own reads as it opened (its default spacing measures 'W')
  laidOut = [];
  keepWidthsMeasured(term);
  expect(reads - opened).toBe(FILLED.length);
  // Every copy was in the container before the first width was read, so one layout served them all.
  expect(Math.min(...laidOut)).toBeGreaterThanOrEqual(FILLED.length);
  // And they are gone again: only xterm's own four measuring elements stay.
  expect(cache._container.childElementCount).toBe(4);

  expect(cache._flat['A'.charCodeAt(0)]).toBe(8);
  expect(cache._flat[' '.charCodeAt(0)]).toBe(8);
  expect(cache._holey?.get('AB')).toBe(9);
  expect(cache._holey?.get('─')).toBe(8);
  const get = (cache as unknown as { get(c: string, bold: boolean, italic: boolean): number }).get.bind(cache);
  const before = reads;
  expect([get('A', false, false), get('~', false, false), get('A', true, false), get('⏺', false, false)]).toEqual([8, 8, 9, 8]);
  expect(reads).toBe(before);
});

it('measures them again whenever xterm empties the cache (a font, character size or pixel ratio change)', () => {
  const cache = cacheOf();
  const opened = reads;
  keepWidthsMeasured(term);
  keepWidthsMeasured(term); // taken in hand once: a second call measures nothing
  expect(reads - opened).toBe(FILLED.length);
  width = (el) => (el.textContent ?? '').length * 10;
  cache.clear();
  expect(reads - opened).toBe(2 * FILLED.length);
  expect(cache._flat['A'.charCodeAt(0)]).toBe(10);
  expect(cache._holey?.get('AB')).toBe(10);
});

it('writes no width of 0, as xterm keeps none: a terminal off screen is measured later, when it draws', () => {
  const cache = cacheOf();
  width = () => 0;
  fillWidths(cache);
  expect(cache._flat['A'.charCodeAt(0)]).toBe(FLAT_UNSET);
  expect(cache._holey?.has('AB')).toBe(false);
  expect(REPEAT).toBe(32);
});

it('leaves a terminal without that cache alone (the graphics-card renderer, or an xterm that moved it)', () => {
  expect(widthCacheOf(undefined)).toBeUndefined();
  expect(widthCacheOf({ _core: { _renderService: { _renderer: { value: {} } } } })).toBeUndefined();
  expect(widthCacheOf({ _core: { _renderService: { _renderer: { value: { _widthCache: { _flat: [], clear() {} } } } } } })).toBeUndefined();
  expect(() => keepWidthsMeasured({})).not.toThrow();
});

// t-12075: the terminals of a page that share a font take the widths the first measured, with no layout of their own.
const another = (options: ConstructorParameters<typeof Terminal>[0] = {}) => {
  const el = document.createElement('div');
  document.body.append(el);
  const second = new Terminal(options);
  second.open(el);
  return { second, el };
};

it('lets a second terminal of the same font take the first one\'s widths without measuring', () => {
  keepWidthsMeasured(term);
  const { second, el } = another();
  const before = reads;
  keepWidthsMeasured(second);
  expect(reads).toBe(before);
  const copy = widthCacheOf(second) as WidthCache;
  expect(copy._flat['A'.charCodeAt(0)]).toBe(8);
  expect(copy._holey?.get('AB')).toBe(9);
  expect(copy._holey?.get('─')).toBe(8);
  second.dispose();
  el.remove();
});

it('measures again for another font size, and for another pixel ratio', () => {
  keepWidthsMeasured(term);
  const { second, el } = another({ fontSize: 20 });
  const before = reads;
  keepWidthsMeasured(second);
  expect(reads - before).toBe(FILLED.length);
  const dpr = window.devicePixelRatio;
  Object.defineProperty(window, 'devicePixelRatio', { configurable: true, value: 2 });
  const { second: third, el: el3 } = another();
  const beforeThird = reads;
  keepWidthsMeasured(third);
  expect(reads - beforeThird).toBe(FILLED.length);
  Object.defineProperty(window, 'devicePixelRatio', { configurable: true, value: dpr });
  for (const x of [second, third]) x.dispose();
  el.remove();
  el3.remove();
});

// The fonts tests install a fake `document.fonts`; widthCache.ts watches it once per module (`fontsWatched`), so its `loadingdone` listener
// belongs to the first fake used in this file: only the first of them can fire it.
it('keeps and copies nothing while the page\'s fonts load, and forgets what it kept when one finishes loading', () => {
  let status = 'loading';
  const listeners: Array<() => void> = [];
  Object.defineProperty(document, 'fonts', { configurable: true, value: { get status() { return status; }, addEventListener: (_: string, f: () => void) => { listeners.push(f); } } });
  try {
    keepWidthsMeasured(term); // measured while loading: not shared
    status = 'loaded';
    const { second, el } = another();
    const before = reads;
    keepWidthsMeasured(second);
    expect(reads - before).toBe(FILLED.length); // nothing to copy, so it measures (and shares)
    const { second: third, el: el3 } = another();
    const beforeThird = reads;
    keepWidthsMeasured(third);
    expect(reads).toBe(beforeThird); // now it copies
    for (const f of listeners) f(); // a font finished loading
    const { second: fourth, el: el4 } = another();
    const beforeFourth = reads;
    keepWidthsMeasured(fourth);
    expect(reads - beforeFourth).toBe(FILLED.length);
    for (const x of [second, third, fourth]) x.dispose();
    for (const e of [el, el3, el4]) e.remove();
  } finally {
    Reflect.deleteProperty(document, 'fonts');
  }
});

it('keeps the widths of a few fonts only, the oldest leaving first', () => {
  const made: Array<{ second: Terminal; el: HTMLElement }> = [];
  for (let size = 10; size < 10 + MAX_SHARED + 1; size++) {
    const one = another({ fontSize: size });
    keepWidthsMeasured(one.second);
    made.push(one);
  }
  const first = another({ fontSize: 10 }); // the first size's entry is gone: it measures again
  const before = reads;
  keepWidthsMeasured(first.second);
  expect(reads - before).toBe(FILLED.length);
  const last = another({ fontSize: 10 + MAX_SHARED }); // the newest is still there: it copies
  const beforeLast = reads;
  keepWidthsMeasured(last.second);
  expect(reads).toBe(beforeLast);
  for (const { second, el } of [...made, first, last]) { second.dispose(); el.remove(); }
});

it('keeps nothing it measured while a font began loading during the measuring', () => {
  let status = 'loaded';
  Object.defineProperty(document, 'fonts', { configurable: true, value: { get status() { return status; }, addEventListener() {} } });
  try {
    const { second, el } = another();
    width = (el2) => { status = 'loading'; return (el2.textContent ?? '').length * 8; }; // the layout starts a font's load
    keepWidthsMeasured(second);
    status = 'loaded';
    width = (el2) => (el2.textContent ?? '').length * 8;
    const next = another();
    const before = reads;
    keepWidthsMeasured(next.second);
    expect(reads - before).toBe(FILLED.length); // nothing was kept, so it measures
    for (const x of [{ second, el }, next]) { x.second.dispose(); x.el.remove(); }
  } finally {
    Reflect.deleteProperty(document, 'fonts');
  }
});
