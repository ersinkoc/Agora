import { useSyncExternalStore } from 'react';
import { chooseListView, keepListView } from '../net/listView';
import { foldProjectId } from '../terminal/typingGrant';
import type { AgentTileModel, UiState } from '../model';
import { replaceHidden } from '../net/hidden';
import { CARD, type CardLook } from '../themes/look';
import { themeStore } from '../themes/store';

export const fields = ['name', 'number', 'role', 'kind', 'model', 'effort', 'context', 'state', 'time', 'doing', 'project', 'machine', 'folder', 'branch', 'files', 'tokens', 'mail', 'shared', 'parent',
  'title', 'mode', 'provider', 'window', 'cost', 'age', 'tool', 'path', 'step', 'reach', 'waiting', 'permissions',
  'confined', 'allowed', 'held', 'commits', 'os', 'online', 'build', 'running', 'interface', 'source', 'auto', 'items', 'missing', 'task', 'task-id', 'claims', 'reviews', 'leases',
  'exit', 'ended', 'memory', 'terminals', 'last-seen', 'files-age', 'commits-age',
  'remaining', 'activity-age', 'host', 'wake-reason', 'models', 'modes', 'commands', 'settings',
  // t-11669 step 4 (ADR-0197): what the agent itself uses on its machine; `memory` is the machine's service, so these are named apart.
  'cpu', 'ram'] as const;
export type Field = typeof fields[number];
// The lists a design's words come from: one source with the theme format's `card` block (ADR-0113 amendment of 2026-12-20).
export const frames = CARD.frame.values;
export const logos = CARD.logo.values;
export const fills = CARD.fill.values;
export const rails = CARD.rail.values;
export const spacing = CARD.spacing.values;
export const densities = CARD.density.values;
export const maxLines = 6;
export interface Layout {
  spacing?: typeof spacing[number];
  /** How much a card shows: `compact` is one line, `rich` adds a 60 second activity strip. Absent is `comfortable`, today's card. */
  density?: typeof densities[number];
  featured?: Field;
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
  outcome: { ...card('ticket', 'small', ['name', 'number'], ['state'], ['age', 'exit'], ['ended'], ['branch', 'files']), rail: 'kind' },
  resources: { ...card('panel', 'none', ['machine', 'online'], ['name', 'number'], ['running', 'terminals'], ['memory'], ['last-seen']), fill: 'tinted' },
  backlog: { ...card('ledger', 'none', ['name', 'branch'], ['held', 'files-age'], ['commits', 'commits-age']), rail: 'number' },
  stopwatch: { ...card('stripe', 'none', ['name', 'tool', 'activity-age']), fill: 'status', spacing: 'tight' },
  headroom: { ...card('panel', 'small', ['name', 'model'], ['remaining'], ['window', 'context'], ['cost']), featured: 'remaining' },
  choices: { ...card('ledger', 'none', ['name', 'host'], ['mode', 'model'], ['models', 'modes'], ['commands', 'settings']), rail: 'kind' },
  pending: { ...card('ticket', 'end', ['number', 'name'], ['mail', 'waiting'], ['wake-reason'], ['reach']), fill: 'tinted' },
  // t-11669 step 4: a plain card with what the agent uses on its own last line (docs/ux/agent-resources.md section 3).
  footprint: card('plain', 'small', ['name', 'number'], ['state', 'time'], ['cpu', 'ram']),
  full: card('ticket', 'small', ['number', 'name', 'role'], ['model', 'effort', 'context'], ['project', 'branch', 'files']),
};

// "Follow the theme" (ADR-0113 amendment of 2026-12-20, t-11470 step 5): a reserved design id, chosen only for all cards (never per
// state, agent, project or machine, and never pinned). Its cards show what Classic's row shows, as lines, in the shape the active theme's
// `card` block suggests; a word the block leaves out is the list's default. A theme with no block draws Classic.
export const THEME_DESIGN = 'theme';
// The two lines of Classic's row, as a design can hold them (three facts a line, so the row keeps two lines' height): who, and how.
export const themeLines: readonly (readonly Field[])[] = [['name', 'number', 'role'], ['model', 'effort', 'context']];
// One layout per theme block, so every state and every card that follows the theme draws the same object (rows keep their memo).
const themed = new WeakMap<CardLook, Layout | undefined>();
export function themeLayout(look: CardLook | undefined): Layout | undefined {
  if (!look) return undefined;
  if (!themed.has(look)) themed.set(look, buildThemeLayout(look));
  return themed.get(look);
}
function buildThemeLayout(look: CardLook): Layout | undefined {
  if (!Object.keys(look).length) return undefined;
  const layout: Layout = {
    frame: look.frame ?? CARD.frame.default, fill: look.fill ?? CARD.fill.default, rail: look.rail ?? CARD.rail.default,
    logo: look.logo ?? CARD.logo.default, lines: themeLines.map((line) => [...line]),
    ...(look.density && look.density !== CARD.density.default ? { density: look.density } : {}),
    ...(look.spacing && look.spacing !== CARD.spacing.default ? { spacing: look.spacing } : {}),
  };
  // A stored theme is the person's data: a word that is somehow off its list draws Classic, never a broken card.
  return valid(layout) ? layout : undefined;
}
// The active theme's card block, for the scheme in use: it changes with the theme, the scheme and another tab's or device's choice.
const activeCard = () => themeStore.active().card;
export function useCardLook(): CardLook | undefined { return useSyncExternalStore(themeStore.subscribe, activeCard, activeCard); }

export const cardStates = ['needs-you', 'working', 'idle', 'finished', 'unknown'] as const satisfies readonly UiState[];
export type StateDesigns = Partial<Record<UiState, string>>;
export type TargetDesigns = Record<string, string>;
export const targetKinds = ['agent', 'project', 'machine'] as const;
type TargetKind = typeof targetKinds[number];
export function targetKey(a: AgentTileModel, kind: TargetKind) {
  const id = kind === 'agent' ? a.id : kind === 'project' ? a.projectId && foldProjectId(a.projectId) : a.machineId ?? a.workspaceRef?.node;
  return id && id.length <= 1024 ? kind + '/' + id : undefined;
}

export function targetMatch(targets: TargetDesigns, a: AgentTileModel) {
  for (const kind of targetKinds) {
    const key = targetKey(a, kind);
    if (key && targets[key]) return targets[key];
  }
}

export interface Preferences { pinned?: string[]; targets?: TargetDesigns; byState?: StateDesigns; selected: string; custom: { id: string; name: string; layout: Layout }[] }
const key = 'fleet.cardThemes.v1';
function valid(layout: Layout) {
  return layout && fills.includes(layout.fill) && rails.includes(layout.rail) && frames.includes(layout.frame) && logos.includes(layout.logo) &&
    (layout.spacing === undefined || spacing.includes(layout.spacing)) && (layout.density === undefined || densities.includes(layout.density)) &&
    Array.isArray(layout.lines) && layout.lines.length > 0 && layout.lines.length <= maxLines &&
    layout.lines.every(line => Array.isArray(line) && line.length <= 3 && line.every(field => fields.includes(field))) &&
    (layout.featured === undefined || layout.lines.some(line => line.includes(layout.featured!))) &&
    layout.lines.flat().includes('name') && new Set(layout.lines.flat()).size === layout.lines.flat().length;
}
export const cardLimit = 100;
export const cardFileBytes = 128 * 1024;
type Design = Pick<Preferences['custom'][number], 'name' | 'layout'>;

// Copy the display settings explicitly in both directions. Never serialize preview data, storage ids,
// file metadata or unknown properties, even if an old browser profile contains extra keys.
function portable({ name, layout }: Design): Design {
  const { frame, logo, fill, rail, lines, featured, spacing, density } = layout;
  return {
    name: replaceHidden(name).replace(/\s+/g, ' ').trim(),
    layout: { frame, logo, fill, rail, lines: lines.map(line => [...line]), featured, spacing, density },
  };
}

export function designFile(designs: readonly Design[]) {
  return JSON.stringify({ format: 'agent-cards', version: 1, designs: designs.map(portable) });
}

export function parseDesignFile(text: string): Design[] | undefined {
  if (text.length > cardFileBytes) return;
  try {
    const data = JSON.parse(text);
    if (data?.format !== 'agent-cards' || data.version !== 1 || !Array.isArray(data.designs) ||
        !data.designs.length || data.designs.length > cardLimit) return;
    const result: Design[] = [];
    for (const entry of data.designs) {
      if (typeof entry?.name !== 'string' || entry.name.length > 128 || !valid(entry.layout)) return;
      const clean = portable(entry);
      if (!clean.name) return;
      result.push(clean);
    }
    return result;
  } catch { return; }
}

export function withLines(layout: Layout, lines: Field[][]): Layout {
  return { ...layout, lines, featured: layout.featured && lines.some(line => line.includes(layout.featured!)) ? layout.featured : undefined };
}

export function readCards(raw: string | null): Preferences {
  const custom: Preferences['custom'] = [];
  const seen = new Set<string>();
  try {
    const data = JSON.parse(raw ?? '{}') as Preferences;
    if (Array.isArray(data.custom)) {
      for (const entry of data.custom) {
        if (!entry || typeof entry.id !== 'string' || !/^user-[a-zA-Z0-9_-]{1,64}$/.test(entry.id) || seen.has(entry.id) ||
            typeof entry.name !== 'string' || !entry.name.trim() || entry.name.length > 128 || !valid(entry.layout)) continue;
        seen.add(entry.id);
        custom.push(entry);
        if (custom.length === cardLimit) break;
      }
    }
    const known = (id: unknown): id is string => typeof id === 'string' && (id === 'classic' || Object.hasOwn(presets, id) || seen.has(id));
    const prefs: Preferences = { selected: known(data.selected) || data.selected === THEME_DESIGN ? data.selected : 'classic', custom };
    if (Array.isArray(data.pinned)) {
      const pinned = [...new Set(data.pinned.filter(known))];
      if (pinned.length) prefs.pinned = pinned;
    }
    for (const state of cardStates) {
      const id = data.byState?.[state];
      if (known(id)) (prefs.byState ??= {})[state] = id;
    }
    if (data.targets && typeof data.targets === 'object') {
      for (const [key, id] of Object.entries(data.targets)) {
        if (/^(agent|project|machine)\/.{1,1024}$/u.test(key) && known(id)) (prefs.targets ??= {})[key] = id;
      }
    }
    return prefs;
  } catch { /* Missing or malformed document. */ }
  return { selected: 'classic', custom };
}

let current: Preferences | undefined;
const listeners = new Set<() => void>();
function load() {
  if (!current) {
    try { current = readCards(localStorage.getItem(key)); } catch { current = readCards(null); }
  }
  return current;
}
function changed(event: StorageEvent) {
  if (event.key !== key && event.key !== null) return;
  current = undefined;
  listeners.forEach(fn => fn());
}
function subscribe(fn: () => void) {
  if (!listeners.size) window.addEventListener('storage', changed);
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
    if (!listeners.size) {
      window.removeEventListener('storage', changed);
      current = undefined;
    }
  };
}

const differ = (a: Record<string, string> = {}, b: Record<string, string> = {}) =>
  [...new Set([...Object.keys(a), ...Object.keys(b)])].some(k => a[k] !== b[k]);

// Only touch the designs edited or explicitly removed in this dialog. A stale edit of the same
// design must not overwrite a newer version or undo a deletion in another window.
export async function saveCards(base: Preferences, changes: Preferences, removed: ReadonlySet<string>) {
  const commit = () => {
    const latest = readCards(localStorage.getItem(key));
    const touched = new Set([...removed, ...changes.custom.map(c => c.id)]);
    for (const id of touched) {
      const was = base.custom.find(c => c.id === id);
      const now = latest.custom.find(c => c.id === id);
      if (removed.has(id) && !now) continue;
      if (JSON.stringify(was) !== JSON.stringify(now)) return 'cards-conflict';
    }
    const custom = [...changes.custom, ...latest.custom.filter(c => !touched.has(c.id))];
    if (custom.length > cardLimit) return 'cards-limit';
    const known = (id: string) => id === 'classic' || Object.hasOwn(presets, id) || custom.some(c => c.id === id);
    const selected = changes.selected === base.selected && !removed.has(latest.selected) ? latest.selected : changes.selected;
    if (!known(selected) && selected !== THEME_DESIGN) return 'cards-conflict';
    const next: Preferences = { selected, custom };
    for (const state of cardStates) {
      const before = base.byState?.[state];
      const now = latest.byState?.[state];
      const wanted = changes.byState?.[state];
      const id = before === wanted ? now : wanted;
      if (before !== wanted && now !== before && now !== wanted) return 'cards-state-conflict';
      if (!id || removed.has(id)) continue;
      if (!known(id)) return 'cards-state-conflict';
      (next.byState ??= {})[state] = id;
    }
    const keys = new Set([base, changes, latest].flatMap(p => Object.keys(p.targets ?? {})));
    for (const key of keys) {
      const before = base.targets?.[key];
      const now = latest.targets?.[key];
      const wanted = changes.targets?.[key];
      const id = before === wanted ? now : wanted;
      if (before !== wanted && now !== before && now !== wanted) return 'cards-target-conflict';
      if (!id || removed.has(id)) continue;
      if (!known(id)) return 'cards-target-conflict';
      (next.targets ??= {})[key] = id;
    }
    // A window only changes the pins it added or removed. Keep unrelated pins from newer saves.
    const before = new Set(base.pinned);
    const wanted = new Set(changes.pinned ?? base.pinned);
    const added = [...wanted].filter(id => !before.has(id));
    if (added.some(id => !known(id) && !removed.has(id))) return 'cards-conflict';
    const kept = (latest.pinned ?? []).filter(id => !before.has(id) || wanted.has(id));
    const pinned = [...new Set([...added, ...kept])].filter(known);
    if (pinned.length) next.pinned = pinned;
    localStorage.setItem(key, JSON.stringify(next));
    current = next;
    // A design chosen for all cards or by state is asked to be seen: the list draws the designs. One for an agent, a project or a machine
    // is drawn inside the view the list has.
    if (changes.selected !== base.selected || differ(changes.byState, base.byState)) chooseListView('design');
    else if (differ(changes.targets, base.targets)) keepListView(base);
    listeners.forEach(fn => fn());
    return undefined;
  };
  try {
    return navigator.locks ? await navigator.locks.request(key, commit) : commit();
  } catch { return 'cards-save-failed'; }
}
export function useCards() { return useSyncExternalStore(subscribe, load, load); }
/** `look`: the active theme's card block, for a person who follows the theme (`useCardLook`). */
export function layoutOf(prefs: Preferences, state?: UiState, look?: CardLook): Layout | undefined {
  const id = (state && prefs.byState?.[state]) ?? prefs.selected;
  if (id === THEME_DESIGN) return themeLayout(look);
  return prefs.custom.find(c => c.id === id)?.layout ?? presets[id];
}

export function showsEnd(layout?: Layout) {
  return layout?.lines.some(line => line.includes('exit') || line.includes('ended'));
}

// Which design a card takes: a design set for its state, else one set for its agent, project or machine, else the one for all cards
// (which may be "Follow the theme").
export function cardViews(prefs: Preferences, look?: CardLook) {
  const views = new Map(cardStates.map(state => {
    const layout = layoutOf(prefs, state, look);
    return [state, { layout, titles: layout?.lines.some(line => line.includes('title')) }] as const;
  }));
  const assigned = new Map([...new Set(Object.values(prefs.targets ?? {}))].map(id => {
    const layout = layoutOf({ selected: id, custom: prefs.custom });
    return [id, { layout, titles: layout?.lines.some(line => line.includes('title')) }] as const;
  }));
  /** The design given to its agent, project or machine; none: it has none of its own. */
  const ownOf = (a: AgentTileModel) => { const id = prefs.targets && targetMatch(prefs.targets, a); return id ? assigned.get(id) : undefined; };
  const viewOf = (a: AgentTileModel) => (prefs.byState?.[a.state] ? undefined : ownOf(a)) ?? views.get(a.state)!;
  const layouts = [...views.values(), ...assigned.values()].map(view => view.layout);
  return { views, layouts, viewOf, ownOf };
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
  return withLines(layout, lines);
}

/** The lines a card takes in a list, for the list's row size: a one-line card is one, a rich card has its activity strip as one more. */
export const cardLineCount = (layout: Layout | undefined) => layout && (layout.density === 'compact' ? 1 : layout.lines.length + (layout.density === 'rich' ? 1 : 0));
