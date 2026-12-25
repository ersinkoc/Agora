// What the person has read, the same in all their windows (t-13484, docs/ux/main-window.md "Finished, not seen yet"): the agents they
// looked at after a turn ended, so another window takes its "New" mark away, and the closed agents they cleared from the list where the
// hub could not forget them (net/dismissed.ts). The hub keeps one value per person under the key `read_marks`, opaque to it; read, merged
// and written as the agent names are (`settingsSync.ts`): by entry the later `at` wins, the hub's on a tie, another person's value
// replaces this browser's, and an older hub, which refuses the key, leaves each window with its own.
//
// The value, format 1 (JSON, in id order): { "agora-read-marks": 1, "seen": { "<node>/<agent>": at }, "cleared": { ... } }. `at` is by the
// hub's clock.
//
// Few writes are made (each sends the whole value, and the hub takes 60 a minute from a person): a look waits `SETTLE_MS` for others (a window that is left sends at once), and
// one that has become pointless meanwhile, since its agent works again, is taken back unsent.
import { SAFE } from '../plugins/safe';
import { MAX_AGENT_KEY } from './agentNames';
import { hubNow } from './hubClock';
import { type KeyedCodec, type ListStore, type Raw, type SyncEnv, createKeyedSync, isObject, mergeByTime } from './settingsSync';
import { tabList } from './tabList';

export const SETTINGS_KEY = 'read_marks';
export const FORMAT_KEY = 'agora-read-marks';
const FORMAT = 1;
const KEY = 'agora.readMarks.v1';
/** The tag of the person whose marks this browser last synced with (`UserSettingsValue.tag`). */
export const TAG_KEY = 'agora.readMarks.sync.tag.v1';
export const SETTLE_MS = 15_000;
/** The most entries kept of each kind; the oldest go first. */
export const MAX_MARKS = 500;

export interface Mark { at: number }
type Kind = 'seen' | 'cleared';
const KINDS: readonly Kind[] = ['seen', 'cleared'];
type Marks = ReadonlyMap<string, Mark>;
const keyOf = (kind: Kind, id: string) => `${kind} ${id}`;

function trim(m: ReadonlyMap<string, Mark>): Map<string, Mark> {
  return new Map(KINDS.flatMap((kind) => [...m].filter(([k]) => k.startsWith(`${kind} `))
    .sort((a, b) => b[1].at - a[1].at || (a[0] < b[0] ? -1 : 1)).slice(0, MAX_MARKS)));
}

const CODEC: KeyedCodec<Mark> = {
  key: SETTINGS_KEY,
  tagKey: TAG_KEY,
  read(text) {
    const items = new Map<string, Mark>();
    let v: unknown;
    try { v = text ? JSON.parse(text) : undefined; } catch { /* nothing kept yet */ }
    const format = isObject(v) ? v[FORMAT_KEY] : undefined;
    if (!isObject(v) || typeof format !== 'number' || !Number.isInteger(format) || format < 1) return { ok: true, remote: { items } };
    if (format > FORMAT) return { ok: false, newer: true };
    for (const kind of KINDS) {
      const of = v[kind];
      if (isObject(of)) for (const [id, at] of Object.entries(of)) {
        if (id && id.length <= MAX_AGENT_KEY && typeof at === 'number' && at > 0 && Number.isFinite(at)) items.set(keyOf(kind, id), { at });
      }
    }
    const extra = Object.entries(v).filter(([k]) => k !== FORMAT_KEY && k !== 'seen' && k !== 'cleared');
    return { ok: true, remote: { items: trim(items), ...(extra.length ? { extra: Object.fromEntries(extra) } : {}) } };
  },
  value(items, extra?: Raw) {
    const of = (kind: Kind) => Object.fromEntries([...items].filter(([k]) => k.startsWith(`${kind} `)).sort((a, b) => (a[0] < b[0] ? -1 : 1))
      .map(([k, e]) => [k.slice(kind.length + 1), e.at]));
    return { [FORMAT_KEY]: FORMAT, seen: of('seen'), cleared: of('cleared'), ...extra };
  },
  merge: (local, remote, limit) => mergeByTime(local, remote, limit, trim),
  same: (a, b) => a.size === b.size && [...a].every(([k, e]) => b.get(k)?.at === e.at),
};

export function createReadMarksSync(env: SyncEnv<Mark>) {
  return createKeyedSync(CODEC, { debounceMs: SETTLE_MS, ...env });
}

const kv = (() => { try { return SAFE || typeof window === 'undefined' ? undefined : window.localStorage; } catch { return undefined; } })();
const tab = tabList(KEY);
const listeners = new Set<() => void>();
const parse = (raw: string | null | undefined): Map<string, Mark> => { const r = CODEC.read(raw ?? ''); return r.ok ? new Map(r.remote.items) : new Map(); };
let marks: Marks = parse(tab.read(kv));

/** The marks now, with what another tab of this browser wrote meanwhile. */
function latest(): Marks {
  const raw = tab.changed(kv);
  if (raw !== undefined) { marks = mergeByTime(marks, { items: parse(raw) }, Number.MAX_SAFE_INTEGER, trim); listeners.forEach((l) => l()); }
  return marks;
}
function save(next: ReadonlyMap<string, Mark>) {
  marks = trim(next);
  tab.write(kv, marks.size ? JSON.stringify(CODEC.value(marks)) : null);
  listeners.forEach((l) => l());
}

export const readMarks = {
  /** Whether the person looked at the agent, in any window, since `since` (when its state began). */
  seenSince: (id: string, since: number): boolean => (marks.get(keyOf('seen', id))?.at ?? 0) >= since,
  /** The closed agents the person cleared from the list, in any window. */
  cleared: (): string[] => [...marks.keys()].filter((k) => k.startsWith('cleared ')).map((k) => k.slice('cleared '.length)),
  add(kind: Kind, ids: readonly string[], now = hubNow()) {
    if (ids.length === 0) return;
    const next = new Map(latest());
    for (const id of ids) next.set(keyOf(kind, id), { at: Math.max(now, (next.get(keyOf(kind, id))?.at ?? 0)) });
    save(next);
  },
  /** An agent works again: that it was looked at before says nothing any more, and is not sent if it still waits. */
  takeBack(ids: readonly string[]) {
    const held = ids.filter((id) => marks.has(keyOf('seen', id)));
    if (held.length === 0) return;
    const next = new Map(latest());
    for (const id of held) next.delete(keyOf('seen', id));
    save(next);
  },
  subscribe(l: () => void) { listeners.add(l); return () => { listeners.delete(l); }; },
  /** For tests. */
  reset() { marks = new Map(); listeners.forEach((l) => l()); },
};

export const readMarksSync = createReadMarksSync({ store: { snapshot: latest, apply: save, subscribe: readMarks.subscribe } satisfies ListStore<Mark>, kv, safe: SAFE });

/** Another tab of this browser signing in as someone else stops this window's syncing at once. */
export function initReadMarksSync() {
  tab.watch(readMarksSync, latest);
  window.addEventListener('storage', (e) => { if (e.key === null || e.key === TAG_KEY) readMarksSync.tagChanged(); });
}
