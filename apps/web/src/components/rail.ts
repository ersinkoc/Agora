import type { IconName } from './Icon';

// The right panel's icon rail: which subjects it offers, in what order, and the one remembered between visits. Its keys (Alt+Shift+1 to 6
// by place) are the side panel's commands, keys/commands.ts.
// Pure, so it is tested without a page.

export type RailTab = 'needs' | 'changes' | 'board' | 'messages' | 'clipboard' | 'usage';

/** `slot`: the key's place (Alt+Shift+`slot` by default), fixed per subject so a key never moves to another one when a tab is left out. */
export interface RailItem { id: RailTab; icon: IconName; labelKey: string; slot: number; badge?: number; alert?: boolean }

export interface RailCounts { needs: number; changed: number; messages: number; hasUsage: boolean }

// The rail's items, in a fixed order so a key always means the same place. Usage appears only when there is something.
// ADR-0024 Amendment C (S5, t-11053): the window shell's right sidebar (`shell`) keeps only Needs you and Clipboard, at Alt+Shift+1 and 2;
// Changes, Projects, Team chat and Usage are places of their own. The old frame (`agora.shell=off`) keeps all six until S6.
export function railItems(c: RailCounts, shell = false): RailItem[] {
  if (shell) {
    return [
      { id: 'needs', icon: 'bell', labelKey: 'attention-title', slot: 1, badge: c.needs, alert: true },
      { id: 'clipboard', icon: 'copy', labelKey: 'clipboard-tab', slot: 2 },
    ];
  }
  return withSlots([
    { id: 'needs', icon: 'bell', labelKey: 'attention-title', badge: c.needs, alert: true },
    { id: 'changes', icon: 'diff', labelKey: 'ide-tab-changes', badge: c.changed },
    { id: 'board', icon: 'folder', labelKey: 'board-title' },
    { id: 'messages', icon: 'chat', labelKey: 'ide-tab-messages', badge: c.messages },
    // t-6188: the copies made in this window and on the person's other devices, each pasted with a click.
    { id: 'clipboard', icon: 'copy', labelKey: 'clipboard-tab' },
    ...(c.hasUsage ? [{ id: 'usage' as const, icon: 'gauge' as const, labelKey: 'ide-tab-usage' }] : []),
  ]);
}
const withSlots = (items: readonly Omit<RailItem, 'slot'>[]): RailItem[] => items.map((x, i) => ({ ...x, slot: i + 1 }));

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
