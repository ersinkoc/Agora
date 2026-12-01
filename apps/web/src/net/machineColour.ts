import { useSyncExternalStore } from 'react';

// ADR-0113 amendment (2026-11-30): a frame colour per machine, so a person does not type into the wrong machine. The colours are the
// agent palette's own tokens (each theme sets them readably) without amber ("needs you"), rose (the danger red, ADR-0102) and
// slate (too close to a plain border to tell a machine by). A machine
// has a colour of its own by default, from its id, so every window and the terminal client agree with no setting; a person may choose
// another on this device. The chosen ones are kept in this browser (like the layout), in a shape a synced setting can take later.

export const MACHINE_COLOURS = ['teal', 'violet', 'sky', 'mint'] as const;
export type MachineColour = (typeof MACHINE_COLOURS)[number];

/** A colour name as the CSS token it stands for. */
export const machineColourVar = (c: MachineColour): string => `var(--agent-${c})`;

/**
 * A machine's own colour: FNV-1a (32 bit) over its id's UTF-8 bytes, modulo the palette. The terminal client computes the same
 * (crates/agora-tui, `machine_colour`); the two share test vectors.
 */
export function defaultMachineColour(machineId: string): MachineColour {
  let h = 0x811c9dc5;
  for (const b of new TextEncoder().encode(machineId)) {
    h ^= b;
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return MACHINE_COLOURS[h % MACHINE_COLOURS.length] as MachineColour;
}

/**
 * The colours of the machines a window knows: those chosen on this device first, then the others in id order, each its own colour or,
 * when a machine before it has that one, the next free one in the palette (so four machines are four colours); with every colour taken,
 * its own. The same machines give the same colours in every window and in the terminal client (shared vectors).
 */
export function assignMachineColours(machineIds: readonly string[], colours: MachineColours = chosen): Map<string, MachineColour> {
  const out = new Map<string, MachineColour>();
  const taken = new Set<MachineColour>();
  for (const id of machineIds) {
    const c = colours.machines[id];
    if (c) { out.set(id, c); taken.add(c); }
  }
  for (const id of [...new Set(machineIds)].filter((m) => !colours.machines[m]).sort()) {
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
const MAX_CHOSEN = 256;

/** Reads a stored value; anything it does not know (an unknown colour, a wrong shape, too many) is left out. */
export function parseMachineColours(text: string | null | undefined): MachineColours {
  const out: MachineColours = { v: 1, machines: {} };
  if (!text) return out;
  try {
    const v = JSON.parse(text) as { v?: unknown; machines?: unknown };
    if (v.v !== 1 || typeof v.machines !== 'object' || v.machines === null) return out;
    for (const [id, c] of Object.entries(v.machines as Record<string, unknown>).slice(0, MAX_CHOSEN)) {
      if (id.length > 0 && id.length <= 256 && (MACHINE_COLOURS as readonly string[]).includes(c as string)) out.machines[id] = c as MachineColour;
    }
  } catch { /* none chosen */ }
  return out;
}

const storage = (): Storage | undefined => { try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; } };
let chosen: MachineColours = parseMachineColours((() => { try { return storage()?.getItem(MACHINE_COLOURS_KEY); } catch { return null; } })());
const listeners = new Set<() => void>();

/**
 * Chooses a machine's colour on this device. Every choice is kept, its own colour too: the colour a machine shows is the assigned one
 * (assignMachineColours), which differs from its own when another machine has that, so forgetting the choice would undo the click.
 */
export function chooseMachineColour(machineId: string, colour: MachineColour): void {
  chosen = { v: 1, machines: { ...chosen.machines, [machineId]: colour } };
  try { storage()?.setItem(MACHINE_COLOURS_KEY, JSON.stringify(chosen)); } catch { /* holds for this visit */ }
  for (const l of listeners) l();
}

const subscribe = (l: () => void) => {
  listeners.add(l);
  // Another tab of this window chose one.
  const onStorage = (e: StorageEvent) => { if (e.key === MACHINE_COLOURS_KEY) { chosen = parseMachineColours(e.newValue); l(); } };
  if (typeof window !== 'undefined') window.addEventListener('storage', onStorage);
  return () => { listeners.delete(l); if (typeof window !== 'undefined') window.removeEventListener('storage', onStorage); };
};

/** The colours chosen on this device, kept current. */
export function useMachineColours(): MachineColours {
  return useSyncExternalStore(subscribe, () => chosen, () => chosen);
}
