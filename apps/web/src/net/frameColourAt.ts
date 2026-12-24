// When a frame colour was chosen on this device (ADR-0113, "frame colours are kept the same on a person's devices"). The choices
// themselves stay where they were (`agora.machineColours.v1`, `agora.projectColours.v1`); this is the time of each one, in ms, so two
// devices can take the newer. An id that has a time here and no colour in its store is a **removal mark**: the person went back to the
// default colour at that time, and the other devices should too. A choice made before this version has no time and counts as 1.
import type { TabOwner } from './tabList';
export const FRAME_COLOUR_AT_KEY = 'agora.frameColours.at.v1';
export type FrameKind = 'machines' | 'projects';
export interface FrameColourAt { v: 1; machines: Record<string, number>; projects: Record<string, number> }

let owner: TabOwner | undefined;
export const watchColourTimes = (sync: TabOwner) => { owner = sync; };
const storage = (): Storage | undefined => {
  owner?.tagChanged();
  if (owner?.status() === 'paused') return;
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
};
const times = (): Record<string, number> => Object.create(null) as Record<string, number>;
const empty = (): FrameColourAt => ({ v: 1, machines: times(), projects: times() });

/** Reads a stored value; anything it does not know (a wrong shape, a time that is not a positive number) is left out. */
export function parseFrameColourAt(text: string | null | undefined): FrameColourAt {
  const out = empty();
  if (!text) return out;
  try {
    const v = JSON.parse(text) as Record<string, unknown>;
    if (v.v !== 1) return out;
    for (const kind of ['machines', 'projects'] as const) {
      const map = v[kind];
      if (typeof map !== 'object' || map === null || Array.isArray(map)) continue;
      for (const [id, at] of Object.entries(map as Record<string, unknown>)) {
        if (id.length > 0 && id.length <= 1024 && typeof at === 'number' && Number.isFinite(at) && at > 0) out[kind][id] = at;
      }
    }
  } catch { /* none kept */ }
  return out;
}

// Read from storage each time, not kept in the module: another tab of this window writes the same key (and its colours), and a time
// read from before that would make a fresh choice look old to the hub. Only when storage is blocked does the visit's own copy serve.
let current: FrameColourAt | undefined;
const load = (): FrameColourAt => {
  const kv = storage();
  if (!kv) return (current ??= empty());
  let raw: string | null | undefined;
  try { raw = kv.getItem(FRAME_COLOUR_AT_KEY); } catch { return (current ??= empty()); }
  return parseFrameColourAt(raw);
};

/** The times kept here. */
export const frameColourTimes = (): FrameColourAt => load();

/** Replaces every time (a sync settled on these). An empty value removes the key. */
export function setFrameColourTimes(next: FrameColourAt): void {
  current = next;
  try {
    if (Object.keys(next.machines).length + Object.keys(next.projects).length === 0) storage()?.removeItem(FRAME_COLOUR_AT_KEY);
    else storage()?.setItem(FRAME_COLOUR_AT_KEY, JSON.stringify(next));
  } catch { /* holds for this visit */ }
}

/** Notes that a colour was chosen for `id` at `at`. */
export function stampFrameColour(kind: FrameKind, id: string, at = Date.now()): void {
  const now = load();
  setFrameColourTimes({ ...now, [kind]: { ...now[kind], [id]: at } });
}

// For tests: forget what this visit held.
export const resetFrameColourTimes = () => { current = undefined; };
