// xterm's page drawing (the DOM renderer) gives every character the width it measured for it, and it measures a character the first
// time a terminal draws it, alone, with `offsetWidth`. That makes the page compute style and layout, and in the middle of drawing rows
// it restyles every row already rebuilt: 5 to 10 ms a character while other panes redraw, so a new terminal's first characters (every
// layout change makes new terminals) gave tasks of 60 to 130 ms (t-10970, docs/design/performance.md). Here a terminal's cache is
// filled at once instead: one copy of xterm's own measuring element per character, all laid out together and read after a single
// layout, and each width written where xterm would have put it. Again whenever xterm empties the cache (a change of font, character
// size or pixel ratio), so that its next drawing finds the widths there.
// The terminals of a page share what the first measured (below, t-12075).
// The cache is a private object of xterm 6.0.0: `widthCache.test.ts` fails when an xterm update moves or reshapes it, and nothing here
// throws when it is not found, so xterm then measures as it always did.

// What xterm's cache holds (src/browser/renderer/dom/WidthCache.ts): `_flat` for the plain variant of the first 256 code points, by code
// point; `_holey` for everything else, keyed by the character with `B` for bold and `I` for italic; `_measureElements` the four spans it
// measures in (plain, bold, italic, bold italic), inside `_container`, which carries the font.
export interface WidthCache {
  _flat: Float32Array;
  _holey: Map<string, number> | undefined;
  _container: HTMLElement;
  _measureElements: HTMLElement[];
  clear(): void;
}

// xterm's own constants: the flat part's size, and how many copies of a character it measures at once (the width is their width / 32).
export const FLAT_SIZE = 256;
export const REPEAT = 32;

// The characters filled at once: printable ASCII, plain and bold, and the box, block, arrow and spinner characters that agents' screens
// draw, plain. Any other character is measured by xterm as before, once.
const ASCII = Array.from({ length: 0x7f - 0x20 }, (_, i) => String.fromCharCode(0x20 + i));
const GLYPHS = [...'─│┌┐└┘├┤┬┴┼╭╮╯╰═║╔╗╚╝█▌▐░▒▓▀▄•·…→←↑↓✓✗✔✘⏺⎿▶◀▸▹●○◆◇■□★☆⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏'];
export const FILLED: readonly (readonly [string, boolean])[] = [
  ...ASCII.map((c) => [c, false] as const),
  ...ASCII.map((c) => [c, true] as const),
  ...GLYPHS.map((c) => [c, false] as const),
];

// The terminal's cache, when its renderer is the DOM one and the cache has the shape above; otherwise nothing (the graphics-card
// renderer has none).
export function widthCacheOf(term: unknown): WidthCache | undefined {
  // xterm's private fields, each checked below before any use.
  type Loose = { [key: string]: Loose | undefined } | undefined;
  const c = (term as Loose)?._core?._renderService?._renderer?.value?._widthCache as Partial<WidthCache> | undefined;
  if (!c || !(c._flat instanceof Float32Array) || c._flat.length !== FLAT_SIZE || !(c._holey instanceof Map)) return undefined;
  if (!(c._container instanceof HTMLElement) || !Array.isArray(c._measureElements) || c._measureElements.length !== 4) return undefined;
  return typeof c.clear === 'function' ? (c as WidthCache) : undefined;
}

// Measures every character of FILLED in one layout and writes the widths into the cache. A width of 0 (a terminal not on screen, so
// nothing is laid out) is not written, as xterm does not keep one either.
export function fillWidths(cache: WidthCache): void {
  const [plain, bold] = cache._measureElements;
  if (!plain || !bold) return;
  const spans = FILLED.map(([c, isBold]) => {
    const el = (isBold ? bold : plain).cloneNode(false) as HTMLElement;
    el.textContent = c.repeat(REPEAT);
    return el;
  });
  cache._container.append(...spans);
  // The first read lays the page out; the others read the same layout.
  FILLED.forEach(([c, isBold], i) => {
    const width = (spans[i] as HTMLElement).offsetWidth / REPEAT;
    if (!(width > 0)) return;
    const cp = c.charCodeAt(0);
    if (!isBold && c.length === 1 && cp < FLAT_SIZE) cache._flat[cp] = width;
    else cache._holey?.set(isBold ? `${c}B` : c, width);
  });
  for (const el of spans) el.remove();
}

const kept = new WeakSet<object>();

// One page, one set of widths (t-12075). A width depends only on the font, its size and weights, the spacing and the pixel ratio, so the
// terminals of a page that share them take the numbers the first one measured instead of each laying the page out again. The first
// terminal of a key measures (fillWidths), the others copy; every width written is one a terminal measured, so a terminal still measures
// any other character itself, once. Nothing is kept, or copied, while the page's fonts are still loading (a width measured in the
// fallback font is wrong for the real one), and a font that finishes loading empties the map.
interface Shared { flat: Float32Array; holey: Map<string, number> }
const shared = new Map<string, Shared>();
/** How many font keys the map keeps (a font or size change makes a new one); the oldest leaves first. */
export const MAX_SHARED = 8;
let fontsWatched = false;

function fontsReady(): boolean {
  const fonts = typeof document === 'undefined' ? undefined : document.fonts;
  if (fonts && !fontsWatched && typeof fonts.addEventListener === 'function') {
    fontsWatched = true;
    fonts.addEventListener('loadingdone', () => shared.clear());
  }
  return !fonts || fonts.status !== 'loading';
}

// The terminal's options that change a character's width, with the pixel ratio; nothing here lays the page out.
export function widthKey(term: unknown): string | undefined {
  const o = (term as { options?: Record<string, unknown> } | undefined)?.options;
  if (!o) return undefined;
  return JSON.stringify([o.fontFamily, o.fontSize, o.fontWeight, o.fontWeightBold, o.letterSpacing, o.lineHeight, typeof window === 'undefined' ? 1 : window.devicePixelRatio]);
}

// A copy of the widths a terminal's cache holds now, without the unset marks (xterm's -9999) and zeros.
function widthsOf(cache: WidthCache): Shared {
  const flat = new Float32Array(FLAT_SIZE).fill(-9999);
  cache._flat.forEach((w, i) => { if (w > 0) flat[i] = w; });
  return { flat, holey: new Map([...(cache._holey ?? [])].filter(([, w]) => w > 0)) };
}

/** Fills the cache from the page's shared widths when a terminal with the same key has measured them, else measures it and shares what it
 *  measured. `again`: xterm emptied the cache, so the widths are measured anew whatever was shared (the key may not tell what changed). */
export function fillShared(cache: WidthCache, key: string | undefined, again = false): void {
  const ready = key !== undefined && fontsReady();
  const known = ready && !again ? shared.get(key) : undefined;
  if (known) {
    known.flat.forEach((w, i) => { if (w > 0) cache._flat[i] = w; });
    known.holey.forEach((w, c) => cache._holey?.set(c, w));
    return;
  }
  fillWidths(cache);
  // Measuring lays the page out, and a font declared but not used yet starts loading then: look again, so widths that may have been
  // measured in the fallback font are not kept (the terminal itself keeps them, as before).
  if (ready && fontsReady()) {
    shared.delete(key);
    shared.set(key, widthsOf(cache));
    while (shared.size > MAX_SHARED) shared.delete(shared.keys().next().value as string);
  }
}

/** Empties the page's shared widths (a test, or a font that finished loading). */
export function forgetSharedWidths(): void { shared.clear(); }

// Fills the terminal's cache now, and again each time xterm empties it. Safe to call more than once: a cache is taken in hand once.
export function keepWidthsMeasured(term: unknown): void {
  const cache = widthCacheOf(term);
  if (!cache || kept.has(cache)) return;
  kept.add(cache);
  fillShared(cache, widthKey(term));
  const clear = cache.clear;
  // xterm empties the cache after it has set the new font on the container (setFont) or taken the new size (a character size or pixel
  // ratio change), so the widths measured right after are the new ones, under the options' new key.
  cache.clear = function (this: WidthCache) {
    clear.call(this);
    fillShared(cache, widthKey(term), true);
  };
}
