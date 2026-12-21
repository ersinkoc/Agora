// xterm's page drawing (the DOM renderer) gives every character the width it measured for it, and it measures a character the first
// time a terminal draws it, alone, with `offsetWidth`. That makes the page compute style and layout, and in the middle of drawing rows
// it restyles every row already rebuilt: 5 to 10 ms a character while other panes redraw, so a new terminal's first characters (every
// layout change makes new terminals) gave tasks of 60 to 130 ms (t-10970, docs/design/performance.md). Here a terminal's cache is
// filled at once instead: one copy of xterm's own measuring element per character, all laid out together and read after a single
// layout, and each width written where xterm would have put it. Again whenever xterm empties the cache (a change of font, character
// size or pixel ratio), so that its next drawing finds the widths there.
// The terminals of a page share what the first measured (below, t-12075), and so do the characters outside those xterm measures alone
// (t-12085): once a page, not once a terminal.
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
  // xterm's lone measure of a character it has no width for (variant: 1 bold, 2 italic); it is called on a miss only.
  _measure?: (c: string, variant: number) => number;
}

// xterm's own constants: the flat part's size, and how many copies of a character it measures at once (the width is their width / 32).
export const FLAT_SIZE = 256;
export const REPEAT = 32;

// The characters filled at once: printable ASCII, plain and bold, and the box, block, arrow and spinner characters that agents' screens
// draw, plain. Any other character is measured by xterm the first time a page draws it, and then kept for the page (t-12085, below).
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
  // An element by its node type, not `instanceof`: a terminal in a window of its own has that window's HTMLElement (t-12085).
  const isElement = (e: unknown) => (e as Partial<Node> | undefined)?.nodeType === 1;
  if (!isElement(c._container) || !Array.isArray(c._measureElements) || c._measureElements.length !== 4) return undefined;
  return typeof c.clear === 'function' ? (c as WidthCache) : undefined;
}

const BOLD = 1;
const ITALIC = 2;
/** A character a cache holds, with the variant xterm measures it in. */
type Extra = readonly [c: string, variant: number];
/** How many characters outside FILLED a font key keeps for a page, and a cache for its refills; the oldest leaves first (t-12085). */
export const MAX_EXTRAS = 512;
/** The longest cell content (UTF-16 units) that is kept: xterm passes grapheme clusters, and a longer one is measured as before. */
export const MAX_EXTRA_LENGTH = 16;
const FILLED_EXTRAS: readonly Extra[] = FILLED.map(([c, isBold]) => [c, isBold ? BOLD : 0] as const);
// The name of a width in `_holey` (and of an extra): the character, then `B` and `I` as xterm keys it; a plain character below 256 is in
// `_flat` instead, by code point.
const nameOf = (c: string, variant: number) => c + (variant & BOLD ? 'B' : '') + (variant & ITALIC ? 'I' : '');
const flatAt = (c: string, variant: number) => (variant === 0 && c.length === 1 && c.charCodeAt(0) < FLAT_SIZE ? c.charCodeAt(0) : -1);
const FILLED_NAMES = new Set(FILLED_EXTRAS.map(([c, v]) => nameOf(c, v)));

// Measures every character of FILLED, and the extras given, in one layout and writes the widths into the cache. A width of 0 (a terminal
// not on screen, so nothing is laid out) is not written, as xterm does not keep one either.
export function fillWidths(cache: WidthCache, extras: Iterable<Extra> = []): void {
  const els = cache._measureElements;
  if (!els[0] || !els[BOLD]) return;
  const all = [...FILLED_EXTRAS, ...[...extras].filter(([c, v]) => !FILLED_NAMES.has(nameOf(c, v)) && els[v])];
  const spans = all.map(([c, v]) => {
    const el = (els[v] as HTMLElement).cloneNode(false) as HTMLElement;
    el.textContent = c.repeat(REPEAT);
    return el;
  });
  cache._container.append(...spans);
  // The first read lays the page out; the others read the same layout.
  all.forEach(([c, v], i) => {
    const width = (spans[i] as HTMLElement).offsetWidth / REPEAT;
    if (!(width > 0)) return;
    const at = flatAt(c, v);
    if (at >= 0) cache._flat[at] = width;
    else cache._holey?.set(nameOf(c, v), width);
  });
  for (const el of spans) el.remove();
}

// Two extras maps in one, `newer`'s last, at most MAX_EXTRAS (the oldest leave first).
function mergeExtras(older: Map<string, Extra>, newer: Map<string, Extra>): Map<string, Extra> {
  const all = new Map(older);
  for (const [name, extra] of newer) { all.delete(name); all.set(name, extra); }
  while (all.size > MAX_EXTRAS) all.delete(all.keys().next().value as string);
  return all;
}

// Keeps `c` in an extras map, the newest last, at most MAX_EXTRAS; returns the name that left, if one did.
function remember(extras: Map<string, Extra>, c: string, variant: number): string | undefined {
  const name = nameOf(c, variant);
  if (FILLED_NAMES.has(name)) return undefined;
  extras.delete(name);
  extras.set(name, [c, variant]);
  if (extras.size <= MAX_EXTRAS) return undefined;
  const oldest = extras.keys().next().value as string;
  extras.delete(oldest);
  return oldest;
}

// One document, one set of widths (t-12075; per document since t-12085, as a window of its own has its own fonts and pixel ratio). A
// width depends only on the font, its size and weights, the spacing and the pixel ratio (widthKey), so the terminals of a document that
// share them take the numbers the first one measured instead of each laying the page out again. The first terminal of a key measures
// (fillWidths), the others copy. A character outside FILLED that xterm measures alone is added to the key's entry, so another terminal
// of the key takes it instead of measuring it again (t-12085). Nothing is kept, or copied, while the document's fonts are loading (a
// width measured in the fallback font is wrong for the real one), and a font that finishes loading empties the entries of the keys
// that name it and refills the kept caches (below).
interface Shared { flat: Float32Array; holey: Map<string, number>; extras: Map<string, Extra> }
interface Page {
  shared: Map<string, Shared>;
  refill: number;
  loaded: Set<string> | undefined;
  // The `document.fonts.ready` wait (t-12085): armed once a fill is made while the fonts load, with the families then still loading.
  readyArmed: boolean;
  pending: Set<string> | undefined;
}
const pages = new WeakMap<Document, Page>();
/** How many font keys a document keeps (a font or size change makes a new one); the oldest leaves first. */
export const MAX_SHARED = 8;

// The caches taken in hand (t-12085): each with its terminal, document, current key, xterm's own clear, and the characters outside
// FILLED it met, which its refills measure with the others. Weak, so a terminal that is gone is not held.
interface Kept { term: unknown; doc: Document; key: string | undefined; clear: () => void; extras: Map<string, Extra> }
const kept = new WeakMap<WidthCache, Kept>();
const live = new Set<WeakRef<WidthCache>>();

const watched = new WeakSet<object>();
function pageOf(doc: Document): Page {
  let page = pages.get(doc);
  if (!page) {
    page = { shared: new Map(), refill: 0, loaded: new Set(), readyArmed: false, pending: new Set() };
    pages.set(doc, page);
  }
  const fonts = doc.fonts as FontFaceSet | undefined;
  if (fonts && !watched.has(fonts) && typeof fonts.addEventListener === 'function') {
    watched.add(fonts);
    fonts.addEventListener('loadingdone', (e) => fontLoaded(doc, (e as Partial<FontFaceSetLoadEvent> | undefined)?.fontfaces));
  }
  return page;
}

// A cache filled while the fonts load is refilled once they are all loaded too, whatever the browser says of each load (WebKit's
// `loadingdone` named no face in a benchmark, t-12085): the families of the faces still loading at each such fill are noted, and those
// refilled when `document.fonts.ready` settles (the window's own Inter among them refills no terminal); a set that cannot be listed
// refills them all.
function fontsReady(doc: Document): boolean {
  const page = pageOf(doc);
  const fonts = doc.fonts as FontFaceSet | undefined;
  const ready = !fonts || fonts.status !== 'loading';
  if (!ready && fonts?.ready && typeof fonts.ready.then === 'function') {
    try {
      for (const face of fonts as unknown as Iterable<FontFace>) if (face.status !== 'loaded') page.pending?.add(familyName(face.family));
    } catch {
      page.pending = undefined;
    }
    if (!page.readyArmed) {
      page.readyArmed = true;
      const settle = () => {
        const families = page.pending;
        page.readyArmed = false;
        page.pending = new Set();
        if (!families || families.size) refillLater(doc, families);
      };
      void fonts.ready.then(settle, settle);
    }
  }
  return ready;
}

// The terminal's options that change a character's width, with the document's pixel ratio; nothing here lays the page out. Every input
// of xterm's measuring element is here (`widthCache.test.ts` lists them).
export function widthKey(term: unknown, doc?: Document): string | undefined {
  const o = (term as { options?: Record<string, unknown> } | undefined)?.options;
  if (!o) return undefined;
  const view = doc?.defaultView ?? (typeof window === 'undefined' ? undefined : window);
  return JSON.stringify([o.fontFamily, o.fontSize, o.fontWeight, o.fontWeightBold, o.letterSpacing, o.lineHeight, view?.devicePixelRatio ?? 1]);
}

// A copy of the widths a terminal's cache holds now, without the unset marks (xterm's -9999) and zeros, with the extras it met.
function widthsOf(cache: WidthCache, extras: Map<string, Extra>): Shared {
  const flat = new Float32Array(FLAT_SIZE).fill(-9999);
  cache._flat.forEach((w, i) => { if (w > 0) flat[i] = w; });
  const holey = new Map([...(cache._holey ?? [])].filter(([name, w]) => w > 0 && (FILLED_NAMES.has(name) || extras.has(name))));
  return { flat, holey, extras: new Map(extras) };
}

function copyInto(cache: WidthCache, entry: Kept, known: Shared): void {
  known.flat.forEach((w, i) => { if (w > 0) cache._flat[i] = w; });
  known.holey.forEach((w, c) => cache._holey?.set(c, w));
  for (const [c, v] of known.extras.values()) remember(entry.extras, c, v);
}

// Fills the cache from the document's shared widths when a terminal with the same key has measured them, else measures it (with the
// extras it met) and shares what it measured. `again`: xterm emptied the cache, so the widths are measured anew whatever was shared (the
// key may not tell what changed).
function fillShared(cache: WidthCache, entry: Kept, again = false): void {
  const { doc, key } = entry;
  const ready = key !== undefined && fontsReady(doc);
  const shared = pageOf(doc).shared;
  const known = ready && !again ? shared.get(key) : undefined;
  if (known) { copyInto(cache, entry, known); return; }
  // Measured again after xterm emptied the cache: the characters the key's other terminals shared are measured in this layout too, so
  // the key's entry keeps them instead of each being measured alone once more (agent-249's S2).
  const old = ready && again ? shared.get(key) : undefined;
  const extras = old ? mergeExtras(old.extras, entry.extras) : entry.extras;
  fillWidths(cache, extras.values());
  // Measuring lays the page out, and a font declared but not used yet starts loading then: look again, so widths that may have been
  // measured in the fallback font are not kept (the terminal itself keeps them, as before). A terminal off screen measured nothing:
  // there is nothing to share (t-12085; the next one of its font measures instead).
  if (ready && fontsReady(doc) && cache._flat.some((w) => w > 0)) {
    shared.delete(key);
    shared.set(key, widthsOf(cache, extras));
    while (shared.size > MAX_SHARED) shared.delete(shared.keys().next().value as string);
  }
}

// Whether the fonts that draw `c` are loaded: a face whose unicode range holds `c` may start loading only when `c` is first measured, in
// the fallback, while the document's status still says loaded (agent-249's M2). Such a width is the terminal's own until a refill.
function settled(entry: Kept, c: string, variant: number): boolean {
  const fonts = entry.doc.fonts as FontFaceSet | undefined;
  if (!fonts || typeof fonts.check !== 'function') return true;
  const o = (entry.term as { options?: Record<string, unknown> }).options ?? {};
  const weight = variant & BOLD ? o.fontWeightBold : o.fontWeight;
  try {
    return fonts.check(`${variant & ITALIC ? 'italic ' : ''}${String(weight ?? 'normal')} ${String(o.fontSize)}px ${String(o.fontFamily)}`, c);
  } catch {
    return false;
  }
}

// xterm measures a character it has no width for alone (one layout). The kept cache's measure first looks in its document's widths for
// the key, and what it measures itself it adds there when the fonts that draw it are loaded: a character is measured alone once a
// document. xterm calls this on a miss only: a width a cache holds costs nothing more.
function shareMisses(cache: WidthCache, entry: Kept): void {
  const own = cache._measure;
  if (typeof own !== 'function') return;
  cache._measure = function (this: WidthCache, c: string, variant: number): number {
    const at = flatAt(c, variant);
    const name = nameOf(c, variant);
    const known = entry.key === undefined ? undefined : pages.get(entry.doc)?.shared.get(entry.key);
    const width = known ? (at >= 0 ? known.flat[at] : known.holey.get(name)) : undefined;
    if (width !== undefined && width > 0) { remember(entry.extras, c, variant); return width; }
    const measured = own.call(this, c, variant);
    if (c.length > MAX_EXTRA_LENGTH) return measured;
    remember(entry.extras, c, variant);
    if (measured > 0 && known && fontsReady(entry.doc) && settled(entry, c, variant)) {
      if (at >= 0) known.flat[at] = measured;
      else known.holey.set(name, measured);
      const gone = remember(known.extras, c, variant);
      // Only `holey` grows; a plain Latin-1 character that leaves keeps its width in `flat`, which has a fixed size and still holds a
      // right width for the key.
      if (gone !== undefined) known.holey.delete(gone);
    }
    return measured;
  };
}

// t-12085: a terminal that filled its cache while the document's fonts loaded holds widths measured in the fallback font, and kept them
// until xterm emptied the cache. Once a font finishes loading, every kept cache of that document whose font list names it is emptied
// (xterm's own clear) and filled as when it was taken in hand, with the characters outside FILLED it met in the same layout: the
// terminals of one font share one layout. A terminal whose widths changed draws its rows again, which then take the new widths; one
// whose did not is left alone. The refill waits a frame, as WebKit tells of a load before its layout uses the new font. A load that does
// not say which faces it was, and the moment all fonts are loaded after a cache was filled while they loaded, refill them all; the
// window's own Inter loads cost the terminals nothing.
const familyName = (f: string) => f.trim().replace(/^['"]|['"]$/g, '').toLowerCase();
function usesLoaded(key: string | undefined, families: Set<string> | undefined): boolean {
  if (!families) return true;
  const family = key === undefined ? undefined : (JSON.parse(key) as unknown[])[0];
  return typeof family !== 'string' || family.split(',').some((f) => families.has(familyName(f)));
}

function fontLoaded(doc: Document, faces: readonly FontFace[] | undefined): void {
  // An event that names no face says nothing of which: every terminal is refilled.
  refillLater(doc, faces?.length ? new Set(faces.map((f) => familyName(f.family))) : undefined);
}

function refillLater(doc: Document, families: Set<string> | undefined): void {
  const page = pageOf(doc);
  if (page.loaded) {
    if (families) for (const f of families) page.loaded.add(f);
    else page.loaded = undefined;
  }
  for (const key of [...page.shared.keys()]) if (usesLoaded(key, page.loaded)) page.shared.delete(key);
  if (page.refill) return;
  const view = doc.defaultView;
  const later = view && typeof view.requestAnimationFrame === 'function' ? (f: () => void) => view.requestAnimationFrame(f) : (f: () => void) => setTimeout(f, 0);
  page.refill = later(() => {
    const families = page.loaded;
    page.refill = 0;
    page.loaded = new Set();
    refillKept(doc, families);
  }) as unknown as number;
}

function refillKept(doc: Document, families: Set<string> | undefined): void {
  const shared = pageOf(doc).shared;
  for (const key of [...shared.keys()]) if (usesLoaded(key, families)) shared.delete(key);
  const unmeasured: Array<[WidthCache, Kept]> = [];
  for (const ref of live) {
    const cache = ref.deref();
    const entry = cache && kept.get(cache);
    // xterm's dispose takes the container out of the page and drops the variable part of the cache.
    if (!cache || !entry || !cache._holey || !cache._container.isConnected) { live.delete(ref); continue; }
    if (entry.doc !== doc || !usesLoaded(entry.key, families)) continue;
    const before = cache._flat.slice();
    const beforeHoley = new Map(cache._holey);
    entry.clear.call(cache);
    entry.key = widthKey(entry.term, doc);
    fillShared(cache, entry);
    if (!cache._flat.some((w) => w > 0)) unmeasured.push([cache, entry]);
    const changed = cache._flat.some((w, i) => w > 0 && w !== before[i])
      || [...(cache._holey ?? [])].some(([c, w]) => beforeHoley.get(c) !== w);
    const term = entry.term as { rows?: number; refresh?: (start: number, end: number) => void };
    // A terminal whose renderer is gone throws here: it must not stop the refill of the ones after it.
    try { if (changed && typeof term.refresh === 'function' && typeof term.rows === 'number') term.refresh(0, term.rows - 1); } catch { /* its own draw failed; the others still need theirs */ }
  }
  // A terminal off screen lays nothing out: it takes what a terminal of its font measured after it, else xterm measures when it draws.
  for (const [cache, entry] of unmeasured) {
    const known = shared.get(entry.key ?? '');
    if (known) copyInto(cache, entry, known);
  }
}

/** Empties a document's shared widths (a test). */
export function forgetSharedWidths(doc: Document = document): void { pages.get(doc)?.shared.clear(); }

// Fills the terminal's cache now, and again each time xterm empties it. Safe to call more than once: a cache is taken in hand once.
// The document is read once, here: the app makes each terminal in the window that shows it and moves none to another (no `adoptNode`,
// 2026-12-21). A terminal moved to another document would keep this one's widths and frame: read `cache._container.ownerDocument` in
// the measure and at a refill if that ever changes (agent-249's S1).
export function keepWidthsMeasured(term: unknown): void {
  const cache = widthCacheOf(term);
  if (!cache || kept.has(cache)) return;
  const doc = cache._container.ownerDocument;
  const entry: Kept = { term, doc, key: widthKey(term, doc), clear: cache.clear, extras: new Map() };
  kept.set(cache, entry);
  // The set only shrinks at a refill: a long session that opens and closes many terminals sweeps it as it grows.
  if (live.size >= 64) for (const ref of live) if (!ref.deref()?._container.isConnected) live.delete(ref);
  live.add(new WeakRef(cache));
  fillShared(cache, entry);
  shareMisses(cache, entry);
  // xterm empties the cache after it has set the new font on the container (setFont) or taken the new size (a character size or pixel
  // ratio change), so the widths measured right after are the new ones, under the options' new key.
  cache.clear = function (this: WidthCache) {
    entry.clear.call(this);
    entry.key = widthKey(term, doc);
    fillShared(cache, entry, true);
  };
}
