// Keeping the frame colours a person chose for machines and projects the same on all their devices (ADR-0113, "frame colours are kept
// the same on a person's devices"). The hub keeps one value per person under the key `frame_colours`, opaque to it. This window writes
// it and checks every entry in it again on load: a colour must be one of the four frame colours or `#rrggbb`.
//
// The value, format 1 (JSON, ids in code point order so the same choices give the same bytes on every device):
//   { "agora-frame-colours": 1, "machines": { "<id>": { "colour", "at" } }, "projects": { "<id>": { "colour", "at" } } }
// A custom colour (`#rrggbb`) stands in a field of its own beside them, `"custom": { "machines": {…}, "projects": {…} }` with the same
// entries, and the nearest of the four names is in its place above, with the same time. A window from before custom colours cannot read
// one and would write its own older choice over it; so it shows the near name and carries `custom` along unread. The later of the two
// entries counts, the custom one on a tie: a name chosen, or a choice taken back, in such a window wins. Removal marks are in both.
//
// An empty `colour` is a removal mark: the person went back to the default colour at `at`. Merging is by id, the later `at` wins, the
// hub's on a tie, a time believed only up to the hub's now plus five minutes (`settingsSync.ts`). An entry this window cannot read is
// not applied; it is written back as it was, unless this browser has a choice of its own for that id.
//
// Inside, one list serves both maps: a machine `m` is the id `m:<id>`, a project `p` is `p:<id>`.
import { SAFE } from '../plugins/safe';
import { isCustom } from '../themes/custom';
import { themeSync } from '../themes/sync';
import { oklch } from '../themes/derived';
import { AGENT_COLOURS } from '../themes/tokens';
import { type FrameColourAt, type FrameKind, frameColourTimes, setFrameColourTimes, watchColourTimes } from './frameColourAt';
import { type ColourName, isColourName, MACHINE_COLOURS, type MachineColour, byCodePoint, machineColourChoices, setMachineColourChoices, subscribeMachineColours, watchMachineColours } from './machineColour';
import { type KeyedCodec, type ListStore, type Raw, type SyncEnv, createKeyedSync, isObject, mergeByTime } from './settingsSync';
import { projectColourChoices, setProjectColourChoices, subscribeProjectColours, watchProjectColours } from './projectColour';
import { foldProjectEntries, foldProjectId } from './projectIds';

export const SETTINGS_KEY = 'frame_colours';
export const FORMAT_KEY = 'agora-frame-colours';
export const FORMAT = 1;
/** The tag of the person whose colours this browser last synced with (`UserSettingsValue.tag`). */
export const TAG_KEY = 'agora.frameColours.sync.tag.v1';
/** The most entries kept for each map (500 across both, marks included); the oldest go first. */
export const MAX_PER_KIND = 250;
/** The longest id read, in UTF-8 bytes (ADR-0113): the same number on every device, not a count of UTF-16 units. */
export const MAX_ID = 200;
const idBytes = (id: string) => new TextEncoder().encode(id).length;
/** Where the entries this window cannot read wait to be written back (a key no reader of `extra` would use). */
const UNREAD = '\u0000unread';

/** A colour, or with `colour` empty a mark that the choice was taken back at `at`. */
export interface FrameEntry { colour: MachineColour | ''; at: number }
export type FrameEntries = ReadonlyMap<string, FrameEntry>;
const PREFIX = { machines: 'm:', projects: 'p:' } as const;
const KINDS: readonly FrameKind[] = ['machines', 'projects'];
const CUSTOM = { machines: 'customMachines', projects: 'customProjects' } as const;

/** The named colour nearest to one, for windows from before custom colours. */
export function nearestName(c: MachineColour): ColourName {
  if (!isCustom(c)) return c;
  const hue = (h: string) => { const [, chroma, turn] = oklch(h); const r = (turn * Math.PI) / 180; return [chroma * Math.cos(r), chroma * Math.sin(r)] as const; };
  const from = hue(c);
  const far = (n: ColourName) => { const to = hue(AGENT_COLOURS.dark[n]); return (to[0] - from[0]) ** 2 + (to[1] - from[1]) ** 2; };
  return MACHINE_COLOURS.reduce((best, n) => (far(n) < far(best) ? n : best));
}

export interface RemoteColours { items: Map<string, FrameEntry>; extra?: Raw }
export type ReadColours = { ok: true; remote: RemoteColours } | { ok: false; newer: true };
const NOTHING: RemoteColours = { items: new Map() };

const colourKey = (key: string) => key.startsWith(PREFIX.projects)
  ? PREFIX.projects + foldProjectId(key.slice(PREFIX.projects.length)) : key;

/** Keeps the newest `MAX_PER_KIND` of each map. */
export function trimFrameEntries(m: Map<string, FrameEntry>): Map<string, FrameEntry> {
  const out = new Map<string, FrameEntry>();
  const folded = [...foldProjectEntries(m, colourKey)];
  for (const kind of KINDS) {
    const mine = folded.filter(([id]) => id.startsWith(PREFIX[kind]));
    const kept = mine.length <= MAX_PER_KIND ? mine : mine.sort((a, b) => b[1].at - a[1].at || byCodePoint(a[0], b[0])).slice(0, MAX_PER_KIND);
    for (const [id, e] of kept) out.set(id, e);
  }
  return out;
}

/** Reads the hub's value. Empty, or not this format at all, reads as nothing kept yet; a newer format is not read. Never throws. */
export function readColours(text: string): ReadColours {
  let value: unknown;
  try { value = text ? JSON.parse(text) : undefined; } catch { return { ok: true, remote: NOTHING }; }
  if (!isObject(value)) return { ok: true, remote: NOTHING };
  const format = value[FORMAT_KEY];
  if (typeof format !== 'number' || !Number.isInteger(format) || format < 1) return { ok: true, remote: NOTHING };
  if (format > FORMAT) return { ok: false, newer: true };
  const items = new Map<string, FrameEntry>();
  const unread: Record<string, Raw> = { machines: {}, projects: {}, customMachines: {}, customProjects: {} };
  const custom = isObject(value.custom) ? value.custom : {};
  const readMap = (kind: FrameKind, map: unknown, left: Raw, known: (c: unknown) => boolean) => {
    if (!isObject(map)) return;
    for (const [id, e] of Object.entries(map)) {
      const ok = isObject(e) && id.length > 0 && idBytes(id) <= MAX_ID && (e.colour === '' || known(e.colour));
      if (!ok) { left[id] = e; continue; }
      const n = Number((e as Raw).at);
      const at = Number.isFinite(n) && n > 0 ? n : 0;
      const before = items.get(PREFIX[kind] + id);
      if (!before || at >= before.at) items.set(PREFIX[kind] + id, { colour: (e as Raw).colour as FrameEntry['colour'], at });
    }
  };
  for (const kind of KINDS) {
    readMap(kind, value[kind], unread[kind]!, isColourName);
    readMap(kind, custom[kind], unread[CUSTOM[kind]]!, isCustom);
  }
  const extra: Raw = {};
  for (const k of Object.keys(value).filter((k) => k !== FORMAT_KEY && k !== 'machines' && k !== 'projects' && k !== 'custom').sort()) extra[k] = value[k];
  if (Object.values(unread).some((m) => Object.keys(m).length > 0)) extra[UNREAD] = unread;
  return { ok: true, remote: { items: trimFrameEntries(items), ...(Object.keys(extra).length > 0 ? { extra } : {}) } };
}

/** The value for the hub: ids in code point order; what could not be read is written back as it was, where this browser has no entry. */
export function valueOf(items: FrameEntries, extra?: Raw): Raw {
  const rest: Raw = { ...extra };
  const unread = isObject(rest[UNREAD]) ? (rest[UNREAD] as Record<string, Raw>) : {};
  delete rest[UNREAD];
  const out: Raw = { [FORMAT_KEY]: FORMAT };
  const custom: Raw = {};
  const mapOf = (held: unknown, own: [string, unknown][], mine: ReadonlySet<string>): Raw => {
    const all = new Map<string, unknown>(own);
    for (const [id, raw] of Object.entries(isObject(held) ? held : {})) if (!mine.has(id)) all.set(id, raw);
    return Object.fromEntries([...all].sort((a, b) => byCodePoint(a[0], b[0])));
  };
  for (const kind of KINDS) {
    const own = [...items].filter(([id]) => id.startsWith(PREFIX[kind])).map(([id, e]) => [id.slice(PREFIX[kind].length), e] as const);
    const mine = new Set(own.map(([id]) => id));
    out[kind] = mapOf(unread[kind], own.map(([id, e]) => [id, { colour: e.colour && nearestName(e.colour), at: e.at }]), mine);
    const map = mapOf(unread[CUSTOM[kind]], own.filter(([, e]) => !e.colour || isCustom(e.colour)).map(([id, e]) => [id, { colour: e.colour, at: e.at }]), mine);
    if (Object.keys(map).length > 0) custom[kind] = map;
  }
  return { ...out, ...(Object.keys(custom).length > 0 ? { custom } : {}), ...rest };
}

/** The union of this browser's choices and the hub's: by id the later time, the hub's on a tie; every time cut back to `limit`. Pure. */
export function mergeColours(local: FrameEntries, remote: RemoteColours, limit = Number.MAX_SAFE_INTEGER): Map<string, FrameEntry> {
  return mergeByTime(foldProjectEntries(local, colourKey), { items: foldProjectEntries(remote.items, colourKey), ...(remote.extra ? { extra: remote.extra } : {}) }, limit, trimFrameEntries);
}

const same = (a: FrameEntries, b: FrameEntries) => a.size === b.size && [...a].every(([id, e]) => { const o = b.get(id); return !!o && o.colour === e.colour && o.at === e.at; });

const CODEC: KeyedCodec<FrameEntry> = {
  key: SETTINGS_KEY,
  tagKey: TAG_KEY,
  read: (text) => { const r = readColours(text); return r.ok ? { ok: true, remote: r.remote } : r; },
  value: valueOf,
  merge: (local, remote, limit) => mergeColours(local, remote, limit),
  same,
};

export function createFrameColoursSync(env: SyncEnv<FrameEntry>) {
  return createKeyedSync(CODEC, env);
}
export type FrameColoursSync = ReturnType<typeof createFrameColoursSync>;

// ---- This browser's choices as one list -----------------------------------------------------------------------------------------
/** The choices and times of this browser as the list the sync merges: a chosen colour, or a mark where only a time is left. */
export function entriesOf(choices: Record<FrameKind, Readonly<Record<string, MachineColour>>>, times: FrameColourAt): Map<string, FrameEntry> {
  const out = new Map<string, FrameEntry>();
  for (const kind of KINDS) {
    for (const [id, colour] of Object.entries(choices[kind])) out.set(PREFIX[kind] + id, { colour, at: times[kind][id] ?? 1 });
    for (const [id, at] of Object.entries(times[kind])) if (!(id in choices[kind])) out.set(PREFIX[kind] + id, { colour: '', at });
  }
  return trimFrameEntries(out);
}

/** The inverse: what to keep in this browser once a sync settled on `items`. */
export function splitEntries(items: FrameEntries): { choices: Record<FrameKind, Record<string, MachineColour>>; times: FrameColourAt } {
  const none = () => Object.create(null) as Record<string, MachineColour>;
  const choices = { machines: none(), projects: none() };
  const times: FrameColourAt = { v: 1, machines: Object.create(null) as Record<string, number>, projects: Object.create(null) as Record<string, number> };
  for (const [key, e] of items) {
    const kind: FrameKind = key.startsWith(PREFIX.machines) ? 'machines' : 'projects';
    const id = key.slice(2);
    times[kind][id] = e.at;
    if (e.colour) choices[kind][id] = e.colour;
  }
  return { choices, times };
}

export const framePlace: ListStore<FrameEntry> = {
  snapshot: () => entriesOf({ machines: machineColourChoices(), projects: projectColourChoices() }, frameColourTimes()),
  apply: (items) => {
    const { choices, times } = splitEntries(items);
    setFrameColourTimes(times);
    setMachineColourChoices(choices.machines);
    setProjectColourChoices(choices.projects);
  },
  subscribe: (cb) => { const a = subscribeMachineColours(cb); const b = subscribeProjectColours(cb); return () => { a(); b(); }; },
};

// ---- The window's engine --------------------------------------------------------------------------------------------------------
type KV = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
function storage(): KV | undefined {
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
}
// Safe mode (ADR-0114) never syncs.
export const frameColoursSync: FrameColoursSync = createFrameColoursSync({ store: framePlace, kv: SAFE ? undefined : storage(), safe: SAFE });

type Ask = Parameters<FrameColoursSync['attach']>[0];
let lastAsk: Ask;
let lastHub = false;
const follow = () => { frameColoursSync.attach(themeSync.enabled() ? lastAsk : undefined, themeSync.enabled() && lastHub); };
themeSync.subscribe(follow);

/** The hub this window is connected to. Frame colours follow the themes switch ("Keep my themes the same on my devices"): off, nothing is read or written. */
export function attachFrameColours(ask: Ask, hasHub = !!ask): void { lastAsk = ask; lastHub = hasHub; follow(); }

/** Another tab of this browser signing in as someone else stops this window's syncing at once. */
export function initFrameColoursSync() {
  watchColourTimes(frameColoursSync);
  watchMachineColours(frameColoursSync);
  watchProjectColours(frameColoursSync);
  window.addEventListener('storage', (e) => { if (e.key === null || e.key === TAG_KEY) frameColoursSync.tagChanged(); });
}
