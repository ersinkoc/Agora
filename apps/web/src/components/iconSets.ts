import { useSyncExternalStore } from 'react';
import type { IconNode, LUCIDE } from './iconSet';

// ADR-0113 Amendment (t-6699): the icon set a theme's `chrome.icons` names. `lines` (Lucide, `iconSet.ts`) is in the window's own chunk
// and is what draws whenever nothing else is ready; every other set is a chunk of its own, fetched the first time a theme names it, so
// the window's size does not move for a set nobody picked. While a chunk loads, after one fails to load, and for a word no set has, the
// window draws `lines`: never a blank.
export type IconGlyphs = Readonly<Record<keyof typeof LUCIDE, IconNode>>;

const SETS: Readonly<Record<string, () => Promise<IconGlyphs>>> = {
  rounded: () => import('./iconSetRounded').then((m) => m.TABLER_ROUNDED),
};

const loaded = new Map<string, IconGlyphs>();
const asked = new Set<string>();
const listeners = new Set<() => void>();
let want = 'lines';
let glyphs: IconGlyphs | undefined;

const settle = () => {
  const next = loaded.get(want);
  if (next === glyphs) return;
  glyphs = next;
  for (const l of listeners) l();
};

/** `applyTheme` tells it the theme's icons word (`undefined` or `lines`: the default). Loads the set once, on first use. */
export function chooseIconSet(word: string | undefined) {
  want = word ?? 'lines';
  const load = SETS[want];
  if (load && !loaded.has(want) && !asked.has(want)) {
    const w = want;
    asked.add(w);
    load().then((g) => { loaded.set(w, g); settle(); }, () => { asked.delete(w); });
  }
  settle();
}

const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };
const snapshot = () => glyphs;

/** The same, read once (not a hook). */
export const currentIconGlyphs = (): IconGlyphs | undefined => glyphs;

/** The chosen set's glyphs once it is loaded, else `undefined` (draw `lines`); redraws the icons that use it when that changes. */
export const useIconGlyphs = (): IconGlyphs | undefined => useSyncExternalStore(subscribe, snapshot, snapshot);
