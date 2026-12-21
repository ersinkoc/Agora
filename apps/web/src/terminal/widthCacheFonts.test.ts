// @vitest-environment jsdom
// t-12085: a terminal that filled its width cache before a web font finished loading kept those widths (the fallback font's) until xterm
// emptied its cache. widthCache.ts watches `document.fonts` once per module, so this file installs its fake before the first terminal:
// each test here can fire the fake's `loadingdone` (widthCache.test.ts can only fire it in its first fonts test).
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { Terminal } from '@xterm/xterm';
import { FILLED, forgetSharedWidths, keepWidthsMeasured, widthCacheOf, type WidthCache } from './widthCache';

let status = 'loading';
const listeners: Array<(e: object) => void> = [];
let faces: Array<{ family: string; status: string }> = []; // the document's faces, as `document.fonts` lists them
let resolveReady = () => {};
const ready = { promise: new Promise<void>((r) => { resolveReady = r; }), resolve: () => resolveReady() };
Object.defineProperty(document, 'fonts', {
  configurable: true,
  value: {
    get status() { return status; },
    get ready() { return ready.promise; },
    [Symbol.iterator]: () => faces[Symbol.iterator](),
    addEventListener: (type: string, f: (e: object) => void) => { if (type === 'loadingdone') listeners.push(f); },
  },
});

let reads: number;
let unit: number; // a plain character's width now: the fallback font's, then the loaded one's
let hidden: Set<HTMLElement>; // terminals' hosts that are off screen (nothing in them is laid out)
let made: Array<{ term: Terminal; el: HTMLElement }>;

beforeEach(() => {
  forgetSharedWidths();
  status = 'loading';
  reads = 0;
  unit = 7;
  made = [];
  hidden = new Set();
  Object.defineProperty(HTMLElement.prototype, 'offsetWidth', {
    configurable: true,
    get(this: HTMLElement) {
      if (!this.classList.contains('xterm-char-measure-element')) return 0;
      reads++;
      for (const h of hidden) if (h.contains(this)) return 0;
      return (this.textContent ?? '').length * (this.style.fontWeight === 'bold' ? unit + 1 : unit);
    },
  });
  Object.defineProperty(window, 'matchMedia', { configurable: true, value: () => ({ matches: false, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {} }) });
});

afterEach(() => {
  for (const { term, el } of made) { term.dispose(); el.remove(); }
  Reflect.deleteProperty(HTMLElement.prototype, 'offsetWidth');
  Reflect.deleteProperty(window, 'matchMedia');
});

const open = (options: ConstructorParameters<typeof Terminal>[0] = {}) => {
  const el = document.createElement('div');
  document.body.append(el);
  const term = new Terminal(options);
  term.open(el);
  made.push({ term, el });
  return term;
};
const cacheOf = (term: Terminal): WidthCache => {
  const cache = widthCacheOf(term);
  if (!cache) throw new Error('xterm has no width cache where widthCache.ts looks for it');
  return cache;
};
// The font finishes loading: the page's fonts are loaded, the browser says so, and the refill waits for the next frame (WebKit tells of
// the load before its layout uses the font).
// `families`: the faces the browser says loaded; none: an event that does not say.
const fontLoaded = async (families?: string[]) => {
  unit = 8;
  status = 'loaded';
  for (const f of listeners) f(families ? { fontfaces: families.map((family) => ({ family })) } : {});
  await new Promise((r) => setTimeout(r, 40));
};

it('refills a cache filled in the fallback font once the font finishes loading, without xterm emptying it', async () => {
  const term = open();
  keepWidthsMeasured(term);
  const cache = cacheOf(term);
  expect(cache._flat['A'.charCodeAt(0)]).toBe(7);
  await fontLoaded();
  expect(cache._flat['A'.charCodeAt(0)]).toBe(8);
  expect(cache._holey?.get('AB')).toBe(9);
  expect(cache._holey?.get('─')).toBe(8);
});

it('refills the terminals of one font with one layout, and redraws only those whose widths changed', async () => {
  const a = open();
  const b = open();
  const c = open({ fontSize: 20 });
  for (const t of [a, b, c]) keepWidthsMeasured(t);
  const drawn = [a, b, c].map((t) => vi.spyOn(t, 'refresh'));
  const before = reads;
  await fontLoaded();
  expect(reads - before).toBe(2 * FILLED.length); // one layout per font key: a measures, b copies, c (another size) measures
  for (const t of [a, b, c]) expect(cacheOf(t)._flat['A'.charCodeAt(0)]).toBe(8);
  for (const d of drawn) expect(d).toHaveBeenCalledWith(0, expect.any(Number));
  // Another font that finishes loading and changes no width: nothing is drawn again.
  for (const d of drawn) d.mockClear();
  await fontLoaded();
  for (const d of drawn) expect(d).not.toHaveBeenCalled();
});

it('drops a width xterm measured itself in the fallback font, so that it is measured again in the loaded one', async () => {
  const term = open();
  keepWidthsMeasured(term);
  const cache = cacheOf(term);
  cache._holey?.set('漢', 14); // a character outside the filled ones, as xterm measured it alone while the fallback was in use
  await fontLoaded();
  expect(cache._holey?.has('漢')).toBe(false);
});

it('leaves a terminal that was disposed alone', async () => {
  const term = open();
  keepWidthsMeasured(term);
  const cache = cacheOf(term);
  term.dispose();
  made = made.filter((m) => m.term !== term);
  await expect(fontLoaded()).resolves.toBeUndefined();
  expect(cache._flat['A'.charCodeAt(0)]).toBe(7);
});

it('gives a terminal off screen at the load the widths a terminal of its font measured, measured first or not', async () => {
  const off = open();
  const on = open();
  for (const t of [off, on]) keepWidthsMeasured(t);
  hidden.add(off.element?.parentElement as HTMLElement); // the first of the font, off screen: it measures nothing and shares nothing
  await fontLoaded();
  expect(cacheOf(on)._flat['A'.charCodeAt(0)]).toBe(8);
  expect(cacheOf(off)._flat['A'.charCodeAt(0)]).toBe(8);
  expect(cacheOf(off)._holey?.get('AB')).toBe(9);
});

it('refills only the terminals whose font list names a family that loaded', async () => {
  const mono = open({ fontFamily: "'Bench Mono', monospace" });
  const other = open({ fontFamily: 'courier' });
  for (const t of [mono, other]) keepWidthsMeasured(t);
  const before = reads;
  await fontLoaded(['Inter Variable']); // the window's own font: no terminal names it
  expect(reads).toBe(before);
  expect(cacheOf(mono)._flat['A'.charCodeAt(0)]).toBe(7);
  await fontLoaded(['Bench Mono']);
  expect(reads - before).toBe(FILLED.length);
  expect(cacheOf(mono)._flat['A'.charCodeAt(0)]).toBe(8);
  expect(cacheOf(other)._flat['A'.charCodeAt(0)]).toBe(7);
});

it('refills the terminals after one whose refresh throws', async () => {
  const bad = open();
  const good = open();
  for (const t of [bad, good]) keepWidthsMeasured(t);
  const broken = vi.spyOn(bad, 'refresh').mockImplementation(() => { throw new Error('renderer gone'); });
  await fontLoaded();
  broken.mockRestore();
  expect(cacheOf(good)._flat['A'.charCodeAt(0)]).toBe(8);
});

it('leaves a disposed terminal alone even when its container is still in the page', async () => {
  const gone = open();
  const live = open();
  for (const t of [gone, live]) keepWidthsMeasured(t);
  const drawn = vi.spyOn(gone, 'refresh');
  gone.dispose(); // its host element stays in the document: `isConnected` is true
  made = made.filter((m) => m.term !== gone);
  await fontLoaded();
  const drawnCalls = drawn.mock.calls.length;
  drawn.mockRestore();
  expect(drawnCalls).toBe(0);
  expect(cacheOf(live)._flat['A'.charCodeAt(0)]).toBe(8);
});

// The last test here: it resolves the fake's one `ready`, which every fill made while loading (this test's and the earlier tests') armed
// once; the families noted are those still loading at each such fill. It passes alone too (its own fill arms it).
it('refills the families that were loading when the fonts are ready, for a browser whose load event names no face or never comes', async () => {
  faces = [{ family: 'Inter Variable', status: 'loading' }, { family: 'Bench Mono', status: 'loading' }];
  const term = open({ fontFamily: "'Bench Mono', monospace" });
  const other = open({ fontFamily: 'courier' });
  for (const t of [term, other]) keepWidthsMeasured(t); // filled while the fonts load: the moment they are all loaded is awaited
  unit = 8;
  status = 'loaded';
  for (const f of faces) f.status = 'loaded';
  const before = reads;
  ready.resolve();
  await new Promise((r) => setTimeout(r, 40));
  expect(cacheOf(term)._flat['A'.charCodeAt(0)]).toBe(8);
  expect(cacheOf(other)._flat['A'.charCodeAt(0)]).toBe(7); // names neither Inter nor Bench Mono: not measured again
  expect(reads - before).toBe(FILLED.length);
  // And a load event with an empty list of faces refills too.
  unit = 9;
  for (const f of listeners) f({ fontfaces: [] });
  await new Promise((r) => setTimeout(r, 40));
  expect(cacheOf(term)._flat['A'.charCodeAt(0)]).toBe(9);
});
