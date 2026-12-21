// Where the shell is (a place and the item chosen in it) and how its icon bar is drawn, remembered in this browser. Pure apart from
// storage, which may be blocked: then a choice holds for this visit.
import { useEffect, useState, useSyncExternalStore } from 'react';
import type { PlaceId } from './place';

const PLACE_IDS: readonly PlaceId[] = ['home', 'agents', 'board', 'chat', 'usage', 'machines', 'office', 'settings'];
export const parsePlace = (raw: unknown): PlaceId | undefined => PLACE_IDS.find((p) => p === raw);

const PLACE_KEY = 'agora.shell.place';
const ITEM_KEY = 'agora.shell.item';
export function loadPlace(kv: Pick<Storage, 'getItem'> | undefined = storage()): PlaceId {
  try { return parsePlace(kv?.getItem(PLACE_KEY)) ?? 'home'; } catch { return 'home'; }
}
/** The item chosen in the place, kept with it so a reload comes back to the same section, project or request (if it still exists). */
export function loadItem(kv: Pick<Storage, 'getItem'> | undefined = storage()): string | undefined {
  try { const v = kv?.getItem(ITEM_KEY); return v && v.length <= 512 ? v : undefined; } catch { return undefined; }
}
export function savePlace(place: PlaceId, item?: string, kv: Pick<Storage, 'setItem' | 'removeItem'> | undefined = storage()): void {
  try {
    kv?.setItem(PLACE_KEY, place);
    if (item === undefined) kv?.removeItem(ITEM_KEY);
    else kv?.setItem(ITEM_KEY, item);
  } catch { /* holds for this visit */ }
}

/** What the address bar may be written through: the page's location, or a test's. */
export type AddressBar = Pick<Location, 'hash' | 'replace'>;
let ownWrite: string | undefined;
/** Writes the shell's address for where it now is (ADR-0024 Amendment C, S2): pushed for a person's move, so Back returns to the place
 *  before; replaced for the window's own (the first place shown, an old address taking its new form) and over the bare window address,
 *  which names no place to come back to. Nothing is written over the demo page's address, nor when the address is already this one. */
export function writeAddress(address: string, replace = false, bar: AddressBar | undefined = typeof window === 'undefined' ? undefined : window.location): void {
  if (!bar) return;
  const now = bar.hash;
  if (now === '#/demo' || now === address || (address === '#/' && now === '')) return;
  ownWrite = address;
  if (replace || now === '' || now === '#/') bar.replace(address); else bar.hash = address;
  for (const take of written) take(bar.hash);
}
// t-11532: the window follows its own write at once (the location reads it already), not at the write's hashchange. Two changes made in
// one moment have their events read the location after both, so a write followed by a change back to the address before would
// otherwise net to no change, and the window would stay where the write took it.
const written = new Set<(hash: string) => void>();
/** True, once, for the address change the shell's own write made: the window then leaves the place as it is, because it is there already. */
export function ownAddress(hash: string): boolean {
  const own = ownWrite !== undefined && ownWrite === hash;
  ownWrite = undefined;
  return own;
}

/** The window's address (its hash), followed as it changes, and a way to go to another. */
export function useHash(): [string, (h: string) => void] {
  const [hash, setHash] = useState(window.location.hash);
  useEffect(() => {
    const on = () => setHash(window.location.hash);
    window.addEventListener('hashchange', on);
    written.add(setHash);
    return () => { window.removeEventListener('hashchange', on); written.delete(setHash); };
  }, []);
  return [hash, (h) => { window.location.hash = h; }];
}

/** The icon bar: icons only (52 px) where the hover and the accessible name give the name, or a short label under each icon (76 px).
 *  Icons only by default (ADR-0024 Amendment D move 1, the maintainer's "evet" of 2026-12-20); the labels are a choice in Settings →
 *  Appearance, kept by a browser that stored it. */
export type BarVariant = 'labels' | 'icons';
const BAR_KEY = 'agora.shell.bar';
const listeners = new Set<() => void>();
let variant: BarVariant | undefined;
export function loadBarVariant(kv: Pick<Storage, 'getItem'> | undefined = storage()): BarVariant {
  if (variant) return variant;
  try { variant = kv?.getItem(BAR_KEY) === 'labels' ? 'labels' : 'icons'; } catch { variant = 'icons'; }
  return variant;
}
export function saveBarVariant(v: BarVariant, kv: Pick<Storage, 'setItem'> | undefined = storage()): void {
  variant = v;
  try { kv?.setItem(BAR_KEY, v); } catch { /* holds for this visit */ }
  for (const l of listeners) l();
}
const subscribe = (cb: () => void) => { listeners.add(cb); return () => listeners.delete(cb); };
export const useBarVariant = (): BarVariant => useSyncExternalStore(subscribe, () => loadBarVariant(), () => 'icons');

/** The second area's width (the maintainer, 2026-12-07): dragged on its inner edge, remembered in this browser. At most 560 px and 45 %
 *  of the window, at least 220 px; a double-click on the edge goes back to 288 px. */
export const SIDE_DEFAULT = 288;
export const SIDE_MIN = 220;
const SIDE_MAX = 560;
const SIDE_KEY = 'agora.shell.side.width';
let sideWidth: number | undefined;
export const sideMax = (windowWidth = typeof window !== 'undefined' ? window.innerWidth : 1280): number =>
  Math.max(SIDE_MIN, Math.min(SIDE_MAX, Math.round(windowWidth * 0.45)));
export function loadSideWidth(kv: Pick<Storage, 'getItem'> | undefined = storage()): number {
  if (sideWidth !== undefined) return sideWidth;
  let n = NaN;
  try { n = Number(kv?.getItem(SIDE_KEY) ?? NaN); } catch { /* the default */ }
  sideWidth = Number.isFinite(n) && n >= SIDE_MIN && n <= SIDE_MAX ? Math.round(n) : SIDE_DEFAULT;
  return sideWidth;
}
export function saveSideWidth(px: number, kv: Pick<Storage, 'setItem'> | undefined = storage()): void {
  sideWidth = Math.min(SIDE_MAX, Math.max(SIDE_MIN, Math.round(px)));
  try { kv?.setItem(SIDE_KEY, String(sideWidth)); } catch { /* holds for this visit */ }
  for (const l of listeners) l();
}
/** Only for tests: forget what was read, as a fresh page would. */
export function forgetSideWidth() { sideWidth = undefined; }
export const useSideWidth = (): number => useSyncExternalStore(subscribe, () => loadSideWidth(), () => SIDE_DEFAULT);

/** t-4132 (agent-191, 2026-12-07, after white/agent-85's WebView2 check: at 150 % in a 1200 px window the second area at 45 % and the
 *  open right sidebar left the panes about 200 px): the main area keeps at least this many CSS px. */
export const MAIN_MIN = 480;
/** The right sidebar folded to its rail (2.75rem). */
export const RAIL_PX = 44;
/** The icon bar's width as shell.css draws it: 76 px with labels, 52 px icons only or in a window under 640 px high. */
export const barWidth = (variant: BarVariant, windowHeight: number): number => (variant === 'icons' || windowHeight <= 640 ? 52 : 76);
/** Nightfall's canvas (ADR-0024 Amendment D, N2a) stands 12 px off the list and off the window's end (shell.css `--shell-canvas-gap`):
 *  room the panes do not get, counted with the bar's where the window measures what fits. A window drawn flat (Classic, High contrast)
 *  has no gap. */
export const CANVAS_GAP = 12;
export const canvasInset = (layout: string | undefined = typeof document !== 'undefined' ? document.documentElement.dataset.layout : undefined): number =>
  layout === 'flat' ? 0 : 2 * CANVAS_GAP;
// The root's `data-layout` changes with the theme (themes/apply.ts); a window that measures its frame follows it.
const subscribeLayout = (cb: () => void) => {
  if (typeof document === 'undefined' || typeof MutationObserver === 'undefined') return () => {};
  const watch = new MutationObserver(cb);
  watch.observe(document.documentElement, { attributes: true, attributeFilter: ['data-layout'] });
  return () => watch.disconnect();
};
export const useCanvasInset = (): number => useSyncExternalStore(subscribeLayout, () => canvasInset(), () => 2 * CANVAS_GAP);
/** The second area's width as drawn: as dragged, within 220 px and its cap. */
export const shownSideWidth = (width: number, cap: number): number => Math.min(Math.max(width, SIDE_MIN), Math.max(SIDE_MIN, cap));
/** Whether the right sidebar can show open at `end` px and still leave the panes MAIN_MIN beside the bar and the second area (`side`,
 *  0 when folded); otherwise it folds to its rail by itself until there is room again. */
export const endFits = (windowWidth: number, bar: number, side: number, end: number): boolean => windowWidth - bar - side - end >= MAIN_MIN;
/** The widest the second area may be (drawn and dragged): its own cap (`sideMax`), and no wider than leaves the panes MAIN_MIN beside
 *  the right sidebar as shown (`end`: open, or its rail). Never under 220 px: a window too narrow for both keeps the area at 220. */
export const sideCap = (windowWidth: number, bar: number, end: number): number =>
  Math.max(SIDE_MIN, Math.min(sideMax(windowWidth), windowWidth - bar - end - MAIN_MIN));
const onResize = (cb: () => void) => { window.addEventListener('resize', cb); return () => window.removeEventListener('resize', cb); };
/** The window's size in CSS px, following its resizes. */
export const useWindowWidth = (): number => useSyncExternalStore(onResize, () => window.innerWidth, () => 1280);
export const useWindowHeight = (): number => useSyncExternalStore(onResize, () => window.innerHeight, () => 800);

// A narrow window keeps the phone-sized frame, never the shell: one query for the window and the shell.
const NARROW = '(max-width: 699px)';
export const subscribeNarrow = (cb: () => void) => { const m = typeof window !== 'undefined' ? window.matchMedia?.(NARROW) : undefined; m?.addEventListener?.('change', cb); return () => m?.removeEventListener?.('change', cb); };
export const isNarrow = () => typeof window !== 'undefined' && !!window.matchMedia?.(NARROW).matches;
function storage(): Storage | undefined {
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
}

/** t-4267 (UI round 3, R3-6): whether the right sidebar is open, remembered per place once the person opens or folds it there (Board and
 *  the Office remember folded). A place with no choice follows the window's default, open (the maintainer, t-3974). t-4132's fold for
 *  room still folds it by itself where the panes would be too narrow. */
export type SidebarChoices = Partial<Record<PlaceId, boolean>>;
const SIDEBAR_KEY = 'agora.shell.sidebar.v1';
export function loadSidebarChoices(kv: Pick<Storage, 'getItem'> | undefined = storage()): SidebarChoices {
  try {
    const raw: unknown = JSON.parse(kv?.getItem(SIDEBAR_KEY) ?? '{}');
    if (!raw || typeof raw !== 'object') return {};
    const out: SidebarChoices = {};
    for (const [k, v] of Object.entries(raw)) { const p = parsePlace(k); if (p && typeof v === 'boolean') out[p] = v; }
    return out;
  } catch { return {}; }
}
export function saveSidebarChoices(choices: SidebarChoices, kv: Pick<Storage, 'setItem'> | undefined = storage()): void {
  try { kv?.setItem(SIDEBAR_KEY, JSON.stringify(choices)); } catch { /* holds for this visit */ }
}
