// Where the shell is (a place and the item chosen in it) and how its icon bar is drawn, remembered in this browser. Pure apart from
// storage, which may be blocked: then a choice holds for this visit.
import { useState, useSyncExternalStore } from 'react';
import type { PlaceId } from './place';

const PLACE_IDS: readonly PlaceId[] = ['home', 'needs', 'agents', 'board', 'chat', 'changes', 'usage', 'machines', 'office', 'settings'];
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

/** The icon bar: a short label under each icon (76 px), or icons only (52 px) where the hover gives the name. */
export type BarVariant = 'labels' | 'icons';
const BAR_KEY = 'agora.shell.bar';
const listeners = new Set<() => void>();
let variant: BarVariant | undefined;
export function loadBarVariant(kv: Pick<Storage, 'getItem'> | undefined = storage()): BarVariant {
  if (variant) return variant;
  try { variant = kv?.getItem(BAR_KEY) === 'icons' ? 'icons' : 'labels'; } catch { variant = 'labels'; }
  return variant;
}
export function saveBarVariant(v: BarVariant, kv: Pick<Storage, 'setItem'> | undefined = storage()): void {
  variant = v;
  try { kv?.setItem(BAR_KEY, v); } catch { /* holds for this visit */ }
  for (const l of listeners) l();
}
const subscribe = (cb: () => void) => { listeners.add(cb); return () => listeners.delete(cb); };
export const useBarVariant = (): BarVariant => useSyncExternalStore(subscribe, () => loadBarVariant(), () => 'labels');

// The shell replaces the old frame (agent list, right rail and panels), and is the default (t-3703 S5): `agora.shell=off` in this browser
// brings the old frame back for now. Unit tests keep the old frame unless they ask.
const SHELL_KEY = 'agora.shell';
/** What this browser's storage asks for: the shell unless `agora.shell=off` (storage blocked: the default). */
export function shellWanted(kv: Pick<Storage, 'getItem'> | undefined): boolean {
  try { return kv?.getItem(SHELL_KEY) !== 'off'; } catch { return true; }
}
export function shellEnabled(kv: Pick<Storage, 'getItem'> | undefined = storage()): boolean {
  return import.meta.env.MODE === 'test' ? false : shellWanted(kv);
}

// A narrow window keeps the phone-sized frame, never the shell: one query for the window and the shell.
const NARROW = '(max-width: 699px)';
export const subscribeNarrow = (cb: () => void) => { const m = typeof window !== 'undefined' ? window.matchMedia?.(NARROW) : undefined; m?.addEventListener?.('change', cb); return () => m?.removeEventListener?.('change', cb); };
export const isNarrow = () => typeof window !== 'undefined' && !!window.matchMedia?.(NARROW).matches;
/** Whether this window draws the shell: wanted when the page opened (a switch takes a reload), and the window not narrow. */
export function useShellOn(): boolean {
  const [wanted] = useState(shellEnabled);
  const narrow = useSyncExternalStore(subscribeNarrow, isNarrow, () => false);
  return wanted && !narrow;
}

function storage(): Storage | undefined {
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
}
