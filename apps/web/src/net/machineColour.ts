import { tabList, type TabOwner } from './tabList';
import { stampFrameColour } from './frameColourAt';
import { useSyncExternalStore } from 'react';
import { type Custom, customVar, isCustom } from '../themes/custom';

// ADR-0113 amendment (2026-11-30): a frame colour per machine, so a person does not type into the wrong machine. The colours are the
// agent palette's own tokens (each theme sets them readably) without amber ("needs you"), rose (the danger red, ADR-0102) and
// slate (too close to a plain border to tell a machine by). A machine
// has a colour of its own by default, from its id, so every window and the terminal client agree with no setting; a person may choose
// another on this device. The chosen ones are kept in this browser (like the layout), in a shape a synced setting can take later.

export const MACHINE_COLOURS = ['teal', 'violet', 'sky', 'mint'] as const;
export type ColourName = (typeof MACHINE_COLOURS)[number];
/** One of the four names, or any colour a person chose, as `#rrggbb` (amendment of 2026-12-26). A default is always a name. */
export type MachineColour = ColourName | Custom;
export const isColourName = (c: unknown): c is ColourName => (MACHINE_COLOURS as readonly unknown[]).includes(c);

/** A colour as the CSS value a line, a dot or an icon is drawn in: visible on every surface (themes/custom.ts). */
export const machineColourVar = (c: MachineColour): string => (isCustom(c) ? customVar(c, 'mark') : `var(--agent-${c})`);
/** A colour as it was chosen, for its swatch. */
export const swatchColour = (c: MachineColour): string => (isCustom(c) ? c : `var(--agent-${c})`);

/**
 * A machine's own colour: FNV-1a (32 bit) over its id's UTF-8 bytes, modulo the palette. The terminal client computes the same
 * (crates/agora-tui, `machine_colour`); the two share test vectors.
 */
export function defaultMachineColour(machineId: string): ColourName {
  let h = 0x811c9dc5;
  for (const b of new TextEncoder().encode(machineId)) {
    h ^= b;
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return MACHINE_COLOURS[h % MACHINE_COLOURS.length] as ColourName;
}

/**
 * The colours of the machines a window knows: those chosen on this device first, then the others in id order, each its own colour or,
 * when a machine before it has that one, the next free one in the palette (so four machines are four colours); with every colour taken,
 * its own. The same machines give the same colours in every window and in the terminal client (shared vectors).
 */
export function assignMachineColours(machineIds: readonly string[], colours: MachineColours = chosen()): Map<string, MachineColour> {
  return assignColours(machineIds, colours.machines);
}

/**
 * The collision-free pick behind machine and project colours: the chosen ones first, then the others in code point order (the order of
 * their UTF-8 bytes, as the terminal client sorts them), each its hash colour or the next free one.
 */
export function assignColours(ids: readonly string[], choices: Readonly<Record<string, MachineColour>>): Map<string, MachineColour> {
  const out = new Map<string, MachineColour>();
  const taken = new Set<MachineColour>();
  const has = (id: string) => Object.prototype.hasOwnProperty.call(choices, id);
  for (const id of ids) {
    if (has(id)) { const c = choices[id] as MachineColour; out.set(id, c); taken.add(c); }
  }
  for (const id of [...new Set(ids)].filter((m) => !has(m)).sort(byCodePoint)) {
    const own = MACHINE_COLOURS.indexOf(defaultMachineColour(id));
    let pick = MACHINE_COLOURS[own] as MachineColour;
    for (let step = 0; step < MACHINE_COLOURS.length; step++) {
      const c = MACHINE_COLOURS[(own + step) % MACHINE_COLOURS.length] as MachineColour;
      if (!taken.has(c)) { pick = c; break; }
    }
    out.set(id, pick);
    taken.add(pick);
  }
  return out;
}

/** Code point order, which is UTF-8 byte order (a plain sort compares UTF-16 units and puts U+10000 and above before U+E000). */
export function byCodePoint(a: string, b: string): number {
  const x = [...a];
  const y = [...b];
  for (let i = 0; i < Math.min(x.length, y.length); i++) {
    const d = (x[i] as string).codePointAt(0) as number - ((y[i] as string).codePointAt(0) as number);
    if (d !== 0) return d;
  }
  return x.length - y.length;
}

/**
 * The machines a window colours: every machine it lists (old ones too) and every machine an agent it shows runs on, once each. The
 * pane bars and the machine cards use the same set, so they always agree.
 */
export function knownMachineIds(machines: readonly { id: string }[], agents: readonly { machineId?: string }[]): string[] {
  const ids = new Set<string>();
  for (const m of machines) if (m.id) ids.add(m.id);
  for (const a of agents) if (a.machineId) ids.add(a.machineId);
  return [...ids];
}

/** The colours chosen on this device: `{ v: 1, machines: { <machine id>: <colour> } }`. */
export interface MachineColours { v: 1; machines: Record<string, MachineColour> }
export const MACHINE_COLOURS_KEY = 'agora.machineColours.v1';

/** Reads a stored value; anything it does not know (an unknown colour, a wrong shape, too many) is left out. */
export function parseMachineColours(text: string | null | undefined): MachineColours {
  return { v: 1, machines: parseChoices(text, 'machines', 256) };
}

/** The `field` map of a stored `{ v: 1, <field>: { <id>: <colour> } }`, with only known colours, ids up to `maxId` long, 256 at most. */
export function parseChoices(text: string | null | undefined, field: string, maxId: number): Record<string, MachineColour> {
  const out: Record<string, MachineColour> = Object.create(null) as Record<string, MachineColour>;
  if (!text) return out;
  try {
    const v = JSON.parse(text) as Record<string, unknown>;
    const map = v[field];
    if (v.v !== 1 || typeof map !== 'object' || map === null || Array.isArray(map)) return out;
    for (const [id, c] of Object.entries(map as Record<string, unknown>).slice(0, MAX_CHOSEN)) {
      if (id.length > 0 && id.length <= maxId && (isColourName(c) || isCustom(c))) out[id] = c;
    }
  } catch { /* none chosen */ }
  return out;
}
const MAX_CHOSEN = 256;

/**
 * Colours chosen on this device, kept in the browser's own storage under `key` (like the layout), shared by its tabs. Every choice is
 * kept, an id's own colour too: what shows is the assigned colour, which differs from the own one when another id has that, so forgetting
 * the choice would undo the click.
 */
export function choiceStore<T>(key: string, parse: (text: string | null | undefined) => T) {
  const storage = (): Storage | undefined => { try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; } };
  const tab = tabList(key);
  let value = parse(tab.read(storage()));
  const listeners = new Set<() => void>();
  // Head view and folded groups are device-only. They have no sync engine to watch the key.
  let watched = false;
  const subscribe = (l: () => void) => {
    listeners.add(l);
    const onStorage = (e: StorageEvent) => { if (!watched && e.key === key) { value = parse(e.newValue); l(); } };
    if (typeof window !== 'undefined' && !watched) window.addEventListener('storage', onStorage);
    return () => { listeners.delete(l); if (typeof window !== 'undefined') window.removeEventListener('storage', onStorage); };
  };
  const latest = () => {
    const raw = tab.changed(storage());
    if (raw !== undefined) {
      value = parse(raw);
      for (const l of listeners) l();
    }
    return value;
  };
  return {
    get: (): T => value,
    latest,
    watch: (owner: TabOwner) => { watched = true; tab.watch(owner, latest); },
    set(next: T): void {
      value = next;
      tab.write(storage(), JSON.stringify(next));
      for (const l of listeners) l();
    },
    use: (): T => useSyncExternalStore(subscribe, () => value, () => value),
    subscribe,
  };
}

const machineStore = choiceStore(MACHINE_COLOURS_KEY, parseMachineColours);
export const watchMachineColours = machineStore.watch;
const chosen = (): MachineColours => machineStore.get();

/** `map` with `id` set to `colour`, or without it: the automatic colour again. */
export function withChoice(map: Readonly<Record<string, MachineColour>>, id: string, colour: MachineColour | undefined): Record<string, MachineColour> {
  const { [id]: _, ...rest } = map;
  return colour ? { ...rest, [id]: colour } : rest;
}

/** Chooses a machine's colour on this device (every choice is kept; see choiceStore); none is its automatic one again. */
export function chooseMachineColour(machineId: string, colour: MachineColour | undefined): void {
  stampFrameColour('machines', machineId);
  machineStore.set({ v: 1, machines: withChoice(machineStore.latest().machines, machineId, colour) });
}

/** The machine colours chosen on this device, and what replaces them when a sync with the hub settles (frameColoursSync.ts). */
export const machineColourChoices = (): Readonly<Record<string, MachineColour>> => machineStore.latest().machines;
export const setMachineColourChoices = (machines: Record<string, MachineColour>): void => machineStore.set({ v: 1, machines });
export const subscribeMachineColours = machineStore.subscribe;

/** The colours chosen on this device, kept current. */
export function useMachineColours(): MachineColours {
  return machineStore.use();
}
