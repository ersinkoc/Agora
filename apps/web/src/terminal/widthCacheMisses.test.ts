// @vitest-environment jsdom
// t-12085 part 2: a character outside the 254 widthCache.ts fills was measured alone by each terminal that drew it. Now the first
// terminal of a font measures it (one layout, as before) and the document's other terminals of that font take its width; a refill
// measures the characters a terminal met in the same layout as the 254. This runs the real xterm (its cache's `get` is what draws
// call); `offsetWidth` is given: a character `unit` px a copy, `unit + 1` in bold.
import { afterEach, beforeEach, expect, it } from 'vitest';
import { Terminal } from '@xterm/xterm';
import { FILLED, MAX_EXTRAS, MAX_EXTRA_LENGTH, forgetSharedWidths, keepWidthsMeasured, widthCacheOf, widthKey, type WidthCache } from './widthCache';

let status = 'loaded';
let drawable: (font: string, text: string) => boolean; // document.fonts.check
const listeners: Array<(e: object) => void> = [];
Object.defineProperty(document, 'fonts', {
  configurable: true,
  value: {
    get status() { return status; },
    check: (font: string, text: string) => drawable(font, text),
    addEventListener: (type: string, f: (e: object) => void) => { if (type === 'loadingdone') listeners.push(f); },
  },
});

let reads: number;
let laidOut: number[]; // the measuring container's child count at each read
let unit: number;
let made: Array<{ term: Terminal; el: HTMLElement }>;
const measuring = (prototype: typeof HTMLElement.prototype) => Object.defineProperty(prototype, 'offsetWidth', {
  configurable: true,
  get(this: HTMLElement) {
    if (!this.classList.contains('xterm-char-measure-element')) return 0;
    reads++;
    laidOut.push(this.parentElement?.childElementCount ?? 0);
    return [...(this.textContent ?? '')].length * (this.style.fontWeight === 'bold' ? unit + 1 : unit);
  },
});

beforeEach(() => {
  forgetSharedWidths();
  status = 'loaded';
  drawable = () => true;
  reads = 0;
  laidOut = [];
  unit = 7;
  made = [];
  measuring(HTMLElement.prototype);
  Object.defineProperty(window, 'matchMedia', { configurable: true, value: () => ({ matches: false, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {} }) });
});

afterEach(() => {
  for (const { term, el } of made) { term.dispose(); el.remove(); }
  Reflect.deleteProperty(HTMLElement.prototype, 'offsetWidth');
  Reflect.deleteProperty(window, 'matchMedia');
});

const open = (options: ConstructorParameters<typeof Terminal>[0] = {}, doc: Document = document) => {
  const el = doc.createElement('div');
  doc.body.append(el);
  const term = new Terminal(options);
  term.open(el);
  made.push({ term, el });
  keepWidthsMeasured(term);
  return term;
};
const cacheOf = (term: Terminal): WidthCache => {
  const cache = widthCacheOf(term);
  if (!cache) throw new Error('xterm has no width cache where widthCache.ts looks for it');
  return cache;
};
// What a draw asks of the cache: xterm's own `get`, which measures on a miss.
const draw = (term: Terminal, c: string, bold = false, italic = false) =>
  (cacheOf(term) as unknown as { get(c: string, bold: boolean, italic: boolean): number }).get(c, bold, italic);
const readsOf = (f: () => void) => { const before = reads; f(); return reads - before; };

it("is xterm 6.0.0's lone measure that a miss calls, and a hit does not", () => {
  const term = open();
  const cache = cacheOf(term) as WidthCache & { get(c: string, b: boolean, i: boolean): number };
  expect(typeof cache._measure).toBe('function');
  expect(readsOf(() => draw(term, '漢'))).toBe(1);
  expect(readsOf(() => draw(term, '漢'))).toBe(0);
});

it("lets a second terminal of the font take a character the first measured alone, with no layout", () => {
  const a = open();
  const b = open();
  expect(readsOf(() => { draw(a, '漢'); draw(a, 'é'); draw(a, '漢', true); draw(a, '漢', false, true); })).toBe(4);
  expect(readsOf(() => { draw(b, '漢'); draw(b, 'é'); draw(b, '漢', true); draw(b, '漢', false, true); })).toBe(0);
  expect(cacheOf(b)._holey?.get('漢')).toBe(7);
  expect(cacheOf(b)._holey?.get('漢B')).toBe(8);
  expect(cacheOf(b)._holey?.get('漢I')).toBe(7);
  expect(cacheOf(b)._flat['é'.charCodeAt(0)]).toBe(7);
  // A terminal opened after them copies them with the 254 (its open reads only what xterm itself measures as it opens).
  const c = open();
  expect(readsOf(() => expect(draw(c, '漢')).toBe(7))).toBe(0);
});

it('measures the characters a terminal met with the 254, in one layout, when xterm empties its cache', () => {
  const a = open();
  draw(a, '漢');
  draw(a, '字', true);
  laidOut = [];
  expect(readsOf(() => cacheOf(a).clear())).toBe(FILLED.length + 2);
  expect(Math.min(...laidOut)).toBeGreaterThanOrEqual(FILLED.length + 2);
  expect(readsOf(() => { draw(a, '漢'); draw(a, '字', true); })).toBe(0);
});

it("keeps the characters other terminals of the key shared when xterm empties one terminal's cache", () => {
  const a = open();
  const b = open();
  draw(b, '漢'); // measured alone by b, shared for the key
  draw(a, '字');
  laidOut = [];
  // a's refill measures the key's 漢 with its own 字 and the 254, in one layout.
  expect(readsOf(() => cacheOf(a).clear())).toBe(FILLED.length + 2);
  expect(Math.min(...laidOut)).toBeGreaterThanOrEqual(FILLED.length + 2);
  const c = open();
  expect(readsOf(() => { draw(c, '漢'); draw(c, '字'); })).toBe(0);
});

it('keeps at most MAX_EXTRAS characters a font, the oldest leaving first', () => {
  const a = open();
  const chars = Array.from({ length: MAX_EXTRAS + 1 }, (_, i) => String.fromCodePoint(0x4e00 + i));
  for (const c of chars) draw(a, c);
  const b = open();
  expect(readsOf(() => draw(b, chars[0] as string))).toBe(1);
  expect(readsOf(() => draw(b, chars[MAX_EXTRAS] as string))).toBe(0);
});

it('does not keep a long cell content: it is measured as before', () => {
  const a = open();
  const b = open();
  const long = 'e\u0301'.repeat(MAX_EXTRA_LENGTH);
  draw(a, long);
  expect(readsOf(() => draw(b, long))).toBe(1);
});

it('keeps nothing while the fonts load, nor a character whose font has not loaded yet (a face that starts loading for it)', () => {
  const a = open();
  const b = open();
  status = 'loading';
  draw(a, '漢');
  status = 'loaded';
  expect(readsOf(() => draw(b, '漢'))).toBe(1);
  drawable = (_, text) => text !== '字'; // the face whose range holds 字 started loading when it was measured
  draw(a, '字');
  const c = open();
  expect(readsOf(() => draw(c, '字'))).toBe(1);
});

it('takes a refilled width after a font loads: a terminal opened later gets the new width, not the fallback one', async () => {
  const a = open({ fontFamily: "'Bench Mono', monospace" });
  draw(a, '漢');
  unit = 8;
  const before = reads;
  for (const f of listeners) f({ fontfaces: [{ family: 'Bench Mono' }] });
  await new Promise((r) => setTimeout(r, 40));
  expect(reads - before).toBe(FILLED.length + 1); // the refill measured 漢 with the 254
  expect(cacheOf(a)._holey?.get('漢')).toBe(8);
  const later = open({ fontFamily: "'Bench Mono', monospace" });
  expect(readsOf(() => expect(draw(later, '漢')).toBe(8))).toBe(0);
});

it('keys the widths by every input of the measure, the pixel ratio among them', () => {
  const options = { fontFamily: 'f', fontSize: 13, fontWeight: 400, fontWeightBold: 700, letterSpacing: 1, lineHeight: 1.2 };
  expect(JSON.parse(widthKey({ options }) as string)).toEqual(['f', 13, 400, 700, 1, 1.2, window.devicePixelRatio]);
  const a = open();
  draw(a, '漢');
  const dpr = window.devicePixelRatio;
  Object.defineProperty(window, 'devicePixelRatio', { configurable: true, value: 2 });
  try {
    const b = open();
    expect(readsOf(() => draw(b, '漢'))).toBe(1);
  } finally {
    Object.defineProperty(window, 'devicePixelRatio', { configurable: true, value: dpr });
  }
});

it('shares nothing between two documents (a window of its own has its own fonts)', () => {
  const frame = document.createElement('iframe');
  document.body.append(frame);
  const doc = frame.contentDocument as Document;
  const view = frame.contentWindow as Window & typeof globalThis;
  measuring(view.HTMLElement.prototype);
  Object.defineProperty(view, 'matchMedia', { configurable: true, value: window.matchMedia });
  try {
    const a = open();
    draw(a, '漢');
    const b = open({}, doc);
    expect(cacheOf(b)._container.ownerDocument).toBe(doc);
    expect(readsOf(() => draw(b, '漢'))).toBe(1);
  } finally {
    frame.remove();
  }
});
