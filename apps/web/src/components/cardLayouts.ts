import { useSyncExternalStore } from 'react';

export const fields = ['name', 'number', 'role', 'kind', 'model', 'effort', 'context', 'state', 'time', 'doing', 'project', 'machine', 'folder', 'branch', 'files', 'tokens', 'mail', 'shared', 'parent',
  'title', 'mode', 'provider', 'window', 'cost', 'age', 'tool', 'path', 'step', 'reach', 'waiting', 'permissions',
  'confined', 'allowed', 'held', 'commits', 'os', 'online', 'build', 'running', 'interface', 'source', 'auto', 'items', 'missing', 'task', 'task-id', 'claims', 'reviews', 'leases'] as const;
export type Field = typeof fields[number];
export const frames = ['plain', 'stripe', 'panel', 'ledger', 'ticket'] as const;
export const logos = ['none', 'small', 'large', 'end'] as const;
export const fills = ['base', 'raised', 'tinted', 'status'] as const;
export const rails = ['off', 'number', 'role', 'kind', 'state'] as const;
export const maxLines = 6;
export interface Layout {
  fill: typeof fills[number];
  rail: typeof rails[number];
  frame: typeof frames[number];
  logo: typeof logos[number];
  lines: Field[][];
}
const card = (frame: Layout['frame'], logo: Layout['logo'], ...lines: Field[][]): Layout => ({ frame, logo, lines, fill: frame === 'panel' ? 'raised' : 'base', rail: 'off' });
export const presets: Record<string, Layout> = {
  minimal: card('plain', 'none', ['name']),
  index: card('ticket', 'none', ['number', 'name']),
  roster: card('plain', 'none', ['role', 'name']),
  icons: card('plain', 'small', ['name', 'number']),
  pulse: card('stripe', 'none', ['state', 'name', 'time']),
  delta: card('ledger', 'none', ['name', 'branch', 'files']),
  profile: card('panel', 'large', ['name', 'number'], ['role', 'kind']),
  team: card('stripe', 'end', ['role', 'number'], ['name', 'machine']),
  console: card('ledger', 'none', ['number', 'name', 'mail'], ['doing', 'time']),
  engine: card('plain', 'large', ['model', 'effort'], ['name', 'context']),
  git: card('ticket', 'small', ['name', 'role'], ['branch', 'files']),
  location: card('panel', 'end', ['name', 'number'], ['machine', 'project']),
  watch: card('stripe', 'none', ['name', 'time'], ['state', 'doing']),
  inbox: card('ticket', 'end', ['name', 'mail'], ['role', 'parent', 'state']),
  worktree: card('ledger', 'none', ['name', 'number'], ['folder', 'shared'], ['branch', 'files']),
  capacity: card('panel', 'small', ['name', 'role'], ['model', 'effort'], ['tokens', 'context']),
  directory: card('plain', 'end', ['role', 'number'], ['name', 'kind'], ['project', 'machine']),
  activity: card('stripe', 'large', ['name', 'mail'], ['state', 'time'], ['doing']),
  repository: card('panel', 'none', ['project', 'machine'], ['name', 'role'], ['branch', 'files']),
  spine: { ...card('stripe', 'none', ['name', 'role'], ['model', 'context'], ['state', 'time']), rail: 'number', fill: 'tinted' },
  badge: { ...card('panel', 'large', ['name', 'number'], ['machine', 'online'], ['doing', 'time']), rail: 'role' },
  session: { ...card('panel', 'small', ['name', 'number'], ['title'], ['mode', 'model', 'context']), fill: 'tinted' },
  monitor: { ...card('ledger', 'none', ['name', 'number'], ['machine', 'os', 'online'], ['running', 'build']), rail: 'kind' },
  guard: { ...card('stripe', 'none', ['name', 'role'], ['permissions', 'allowed'], ['confined', 'reach']), fill: 'status' },
  trace: { ...card('ticket', 'none', ['name', 'age'], ['tool', 'path'], ['step']), rail: 'state', fill: 'status' },
  board: { ...card('panel', 'small', ['name', 'role'], ['task-id', 'task'], ['claims', 'reviews', 'leases']), fill: 'tinted' },
  cockpit: { ...card('stripe', 'small', ['name', 'number', 'role'], ['model', 'effort', 'context'], ['state', 'time', 'mail'], ['doing']), fill: 'status' },
  delivery: { ...card('panel', 'none', ['name', 'role'], ['project', 'machine'], ['branch', 'files'], ['task-id', 'task'], ['claims', 'reviews', 'leases']), rail: 'number' },
  dossier: { ...card('ticket', 'none', ['name', 'number'], ['kind', 'model', 'effort'], ['state', 'time', 'mail'], ['title'], ['project', 'branch', 'files'], ['tokens', 'context', 'cost']), rail: 'role', fill: 'tinted' },
  full: card('ticket', 'small', ['number', 'name', 'role'], ['model', 'effort', 'context'], ['project', 'branch', 'files']),
};

export interface Preferences { selected: string; custom: { id: string; name: string; layout: Layout }[] }
const key = 'fleet.cardThemes.v1';
function valid(layout: Layout) {
  return layout && fills.includes(layout.fill) && rails.includes(layout.rail) && frames.includes(layout.frame) && logos.includes(layout.logo) &&
    Array.isArray(layout.lines) && layout.lines.length > 0 && layout.lines.length <= maxLines &&
    layout.lines.every(line => Array.isArray(line) && line.length <= 3 && line.every(field => fields.includes(field))) &&
    layout.lines.flat().includes('name') && new Set(layout.lines.flat()).size === layout.lines.flat().length;
}
export function readCards(raw: string | null): Preferences {
  try {
    const { selected, custom } = JSON.parse(raw ?? '{}') as Preferences;
    if (Array.isArray(custom) && custom.every(c => c.id.startsWith('user-') && typeof c.name === 'string' && valid(c.layout))) {
      return { selected: Object.hasOwn(presets, selected) || custom.some(c => c.id === selected) ? selected : 'classic', custom };
    }
  } catch { /* Corrupt or unavailable storage. */ }
  return { selected: 'classic', custom: [] };
}
let current: Preferences | undefined;
function load() {
  if (!current) {
    try { current = readCards(localStorage.getItem(key)); } catch { current = readCards(null); }
  }
  return current;
}
const listeners = new Set<() => void>();
function subscribe(fn: () => void) { listeners.add(fn); return () => { listeners.delete(fn); }; }
export function saveCards(next: Preferences) {
  current = next;
  try { localStorage.setItem(key, JSON.stringify(next)); } catch { /* Keep for this visit. */ }
  listeners.forEach(fn => fn());
}
export function useCards() { return useSyncExternalStore(subscribe, load, load); }
export function layoutOf(prefs: Preferences) {
  return prefs.custom.find(c => c.id === prefs.selected)?.layout ?? presets[prefs.selected];
}

// A field can occur only once. Move it into an empty slot, or exchange it with the current field.
export function placeField(layout: Layout, row: number, col: number, field: Field | ''): Layout {
  const lines = layout.lines.map(line => [...line]);
  const target = lines[row];
  if (!target || col < 0 || col > target.length || col >= 3) return layout;
  const old = target[col];
  if (field === old) return layout;
  const from = field && lines.find(line => line.includes(field));
  if (old === 'name' && !from) return layout;
  if (from && field) {
    const index = from.indexOf(field);
    if (old) from[index] = old;
    else from.splice(index, 1);
  }
  target.splice(col, 1, ...(field ? [field] : []));
  return { ...layout, lines };
}
