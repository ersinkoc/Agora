import type { IconName } from './Icon';

// The sidebar offers Needs you and Clipboard. Old saved subjects still decode for the fallback.

export type RailTab = 'needs' | 'changes' | 'board' | 'messages' | 'clipboard' | 'usage';

/** `slot`: the key's place (Alt+Shift+`slot` by default), fixed per subject so a key never moves to another one when a tab is left out. */
export interface RailItem { id: RailTab; icon: IconName; labelKey: string; slot: number; badge?: number; alert?: boolean }

export function railItems(needs: number): RailItem[] {
  return [
    { id: 'needs', icon: 'bell', labelKey: 'attention-title', slot: 1, badge: needs, alert: true },
    { id: 'clipboard', icon: 'copy', labelKey: 'clipboard-tab', slot: 2 },
  ];
}

// A badge reads as a number up to 99, then "99+": a long count never widens the rail.
export const badgeText = (n: number): string => (n > 99 ? '99+' : String(n));

// The remembered subject is only used while the rail still offers it (a subject that went away falls back to Needs you).
export function resolveTab(wanted: RailTab | undefined, items: readonly RailItem[]): RailTab {
  // t-5470: the first subject offered when the wanted one is not (Needs you, unless the main area is it).
  return wanted && items.some((x) => x.id === wanted) ? wanted : items[0]?.id ?? 'needs';
}

// `cost` is the old name of `usage`: a device that saved it still lands on the same subject.
const KEY = 'agora.rail.tab';
const TABS: readonly RailTab[] = ['needs', 'changes', 'board', 'messages', 'clipboard', 'usage'];
export function loadRailTab(kv: Pick<Storage, 'getItem'> | undefined = storage()): RailTab | undefined {
  try { const v = kv?.getItem(KEY); return v === 'cost' ? 'usage' : TABS.find((x) => x === v); } catch { return undefined; }
}
export function saveRailTab(tab: RailTab, kv: Pick<Storage, 'setItem'> | undefined = storage()): void {
  try { kv?.setItem(KEY, tab); } catch { /* holds for this visit */ }
}
function storage(): Storage | undefined {
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
}

// A rail button's accessible name carries its count ("Needs you, 1"): the badge itself is only decoration.
export const railLabel = (text: string, badge?: number): string => (badge ? `${text}, ${badge}` : text);
