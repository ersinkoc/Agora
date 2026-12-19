// @vitest-environment jsdom
// t-10970: a terminal's character widths are measured in one layout (widthCache.ts). This runs the real xterm, whose width cache is a
// private object: if an xterm update moves or reshapes it, the first two tests fail here instead of the window silently measuring each
// character alone again. jsdom lays nothing out, so `offsetWidth` is given here: 8 px a plain character, 9 a bold one.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { Terminal } from '@xterm/xterm';
import { FILLED, REPEAT, fillWidths, keepWidthsMeasured, widthCacheOf, type WidthCache } from './widthCache';

const FLAT_UNSET = -9999; // xterm's marker for a width not measured yet

let reads: number;
let laidOut: number[]; // the measuring container's child count at each read
let width: (el: HTMLElement) => number;
let term: Terminal;
let host: HTMLElement;

beforeEach(() => {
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
