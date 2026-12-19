// xterm's page drawing (the DOM renderer) gives every character the width it measured for it, and it measures a character the first
// time a terminal draws it, alone, with `offsetWidth`. That makes the page compute style and layout, and in the middle of drawing rows
// it restyles every row already rebuilt: 5 to 10 ms a character while other panes redraw, so a new terminal's first characters (every
// layout change makes new terminals) gave tasks of 60 to 130 ms (t-10970, docs/design/performance.md). Here a terminal's cache is
// filled at once instead: one copy of xterm's own measuring element per character, all laid out together and read after a single
// layout, and each width written where xterm would have put it. Again whenever xterm empties the cache (a change of font, character
// size or pixel ratio), so that its next drawing finds the widths there.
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

// Fills the terminal's cache now, and again each time xterm empties it. Safe to call more than once: a cache is taken in hand once.
export function keepWidthsMeasured(term: unknown): void {
  const cache = widthCacheOf(term);
  if (!cache || kept.has(cache)) return;
  kept.add(cache);
  fillWidths(cache);
  const clear = cache.clear;
  // xterm empties the cache after it has set the new font on the container (setFont) or taken the new size (a character size or pixel
  // ratio change), so the widths measured right after are the new ones.
  cache.clear = function (this: WidthCache) {
    clear.call(this);
    fillWidths(cache);
  };
}
