// What the window had open: the tabs, which one is in front, one terminal or side by side, which panels are shown. Kept outside the
// window component, so going to Full size, Machines or This device and back finds it as it was; also remembered across reloads in
// this browser (a failure to store it only costs the memory).
export interface Layout {
  pinned: string[];
  active?: string;
  layout: 'single' | 'grid';
  touched: boolean; // the user chose the tabs themselves: stop opening agents for them
  showAgents?: boolean;
  showDetails?: boolean;
  leftWidth?: number;
  rightWidth?: number;
}
const KEY = 'agora.layout';
let current: Layout | undefined;
// What this window itself last loaded or saved: a save writes only the fields this window changed since, onto what is stored now, so
// another window's widths or pins are not undone by a window that only switched agent (F519015's shape). Not the merged record: this
// window still holds its own values, and its next save must not take them for a change (agent-305).
let base: Layout | undefined;
const width = (value: unknown, min: number, max: number): number | undefined =>
  typeof value === 'number' && Number.isFinite(value) && value >= min && value <= max ? value : undefined;
const pinnedIds = (value: unknown): string[] => {
  if (!Array.isArray(value)) return [];
  const seen = new Set<string>();
  return value
    .filter((id): id is string => typeof id === 'string' && id.length > 0 && !seen.has(id) && !!seen.add(id))
    .slice(0, 24);
};

function stored(): Layout | undefined {
  try {
    const v = JSON.parse(window.localStorage.getItem(KEY) ?? 'null');
    if (v && Array.isArray(v.pinned)) {
      return {
        pinned: pinnedIds(v.pinned),
        active: typeof v.active === 'string' ? v.active : undefined,
        layout: v.layout === 'grid' ? 'grid' : 'single',
        touched: !!v.touched,
        showAgents: typeof v.showAgents === 'boolean' ? v.showAgents : undefined,
        showDetails: typeof v.showDetails === 'boolean' ? v.showDetails : undefined,
        leftWidth: width(v.leftWidth, 200, 480),
        rightWidth: width(v.rightWidth, 260, 560),
      };
    }
  } catch { /* nothing remembered */ }
  return undefined;
}

export function loadLayout(): Layout | undefined {
  if (current) return current;
  current = stored();
  base = current;
  return current;
}

const FIELDS = ['pinned', 'active', 'layout', 'touched', 'showAgents', 'showDetails', 'leftWidth', 'rightWidth'] as const;
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

export function saveLayout(next: Layout) {
  current = next;
  const now = stored();
  let written: Layout = next;
  if (now) {
    const merged: Record<string, unknown> = { ...now };
    for (const f of FIELDS) if (!same(next[f], base?.[f])) merged[f] = next[f];
    written = merged as unknown as Layout;
  }
  base = next;
  try { window.localStorage.setItem(KEY, JSON.stringify(written)); } catch { /* holds for this visit */ }
}
