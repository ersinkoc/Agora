// Keeping the names a person gave agents the same on all their devices (ADR-0140). The hub keeps one value per person under the key
// `agent_names` (`UserSettingsGet` / `UserSettingsSet`, the same as the themes' ADR-0113 value): opaque bytes it never reads. This window
// writes it and checks every name in it again on load, with the cleaning of a name typed in the list.
//
// The value, format 1 (JSON, names in id order so the same names give the same bytes on every device):
//   { "agora-agent-names": 1, "names": { "<node>/<agent>": { "name", "at" } } }
// An empty `name` is a mark that the name was cleared (or the agent forgotten) at `at`.
//
// Merging, on every read: by agent, the later `at` wins, the hub's on a tie (two devices never write their own over each other's); a
// time is believed only up to the hub's now plus five minutes. A value of a newer format is neither read nor written over. A value with
// another person's tag (two people signing in to one browser in turn) replaces what this browser holds, and nothing of this browser's
// goes into it. An older hub, which refuses the key or the command, leaves the names in this browser, as before.
import { MAX_AGENT_KEY, type Entry, type Names, latestNames, namesTab, applyAgentNames, cleanAgentName, subscribeAgentNames, trimAgentNames } from './agentNames';
import { SAFE } from '../plugins/safe';
import { type KeyedCodec, type ListStore, type Raw, type SyncEnv, createKeyedSync, isObject, isOlderForKey, mergeByTime } from './settingsSync';

export { MAX_BYTES, DEBOUNCE_MS } from './settingsSync';
export const SETTINGS_KEY = 'agent_names';
export const FORMAT_KEY = 'agora-agent-names';
export const FORMAT = 1;
/** The tag of the person whose names this browser last synced with (`UserSettingsValue.tag`). */
export const TAG_KEY = 'agora.agentNames.sync.tag.v1';

export interface RemoteNames { names: Map<string, Entry>; extra?: Raw }
export type ReadNames = { ok: true; remote: RemoteNames } | { ok: false; newer: true };
const NOTHING: RemoteNames = { names: new Map() };

/** Reads the hub's value. Empty, or not this format at all, reads as nothing kept yet; a newer format is not read. Never throws. */
export function readNames(text: string): ReadNames {
  let value: unknown;
  try { value = text ? JSON.parse(text) : undefined; } catch { return { ok: true, remote: NOTHING }; }
  if (!isObject(value)) return { ok: true, remote: NOTHING };
  const format = value[FORMAT_KEY];
  if (typeof format !== 'number' || !Number.isInteger(format) || format < 1) return { ok: true, remote: NOTHING };
  if (format > FORMAT) return { ok: false, newer: true };
  const names = new Map<string, Entry>();
  if (isObject(value.names)) {
    for (const [id, e] of Object.entries(value.names)) {
      if (!isObject(e) || id.length > MAX_AGENT_KEY || typeof e.name !== 'string') continue;
      const name = cleanAgentName(e.name);
      if (!name && e.name !== '') continue;
      const at = Number(e.at);
      names.set(id, { name, at: Number.isFinite(at) && at > 0 ? at : 0 });
    }
  }
  const extra = Object.keys(value).filter((k) => k !== FORMAT_KEY && k !== 'names').sort();
  const remote: RemoteNames = { names: trimAgentNames(names) };
  if (extra.length > 0) remote.extra = Object.fromEntries(extra.map((k) => [k, value[k]]));
  return { ok: true, remote };
}

/** The value for the hub: names in id order. */
export function valueOf(names: Names, extra?: Raw): Raw {
  const sorted = [...names.entries()].sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
  return { [FORMAT_KEY]: FORMAT, names: Object.fromEntries(sorted.map(([id, e]) => [id, { name: e.name, at: e.at }])), ...extra };
}

/** The union of this browser's names and the hub's: by agent the later time, the hub's on a tie; every time cut back to `limit`. Pure. */
export function mergeNames(local: Names, remote: RemoteNames, limit = Number.MAX_SAFE_INTEGER): Map<string, Entry> {
  return mergeByTime(local, { items: remote.names, ...(remote.extra ? { extra: remote.extra } : {}) }, limit, trimAgentNames);
}

const same = (a: Names, b: Names) => a.size === b.size && [...a].every(([id, e]) => { const o = b.get(id); return !!o && o.name === e.name && o.at === e.at; });

const NAMES: KeyedCodec<Entry> = {
  key: SETTINGS_KEY,
  tagKey: TAG_KEY,
  read: (text) => { const r = readNames(text); return r.ok ? { ok: true, remote: { items: r.remote.names, ...(r.remote.extra ? { extra: r.remote.extra } : {}) } } : r; },
  value: valueOf,
  merge: (local, remote, limit) => mergeNames(local, { names: remote.items, ...(remote.extra ? { extra: remote.extra } : {}) }, limit),
  same,
};

type KV = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
/** Where the names are kept in this browser (agentNames.ts; a stand-in in tests). */
export type NamesStore = ListStore<Entry>;
export type NamesSyncEnv = SyncEnv<Entry>;
/** A hub from before ADR-0140 refuses the key; one from before any settings refuses the command. The names stay in this browser. */
export const isOlderForNames = isOlderForKey;

export function createAgentNamesSync(env: NamesSyncEnv) {
  return createKeyedSync(NAMES, env);
}
export type AgentNamesSync = ReturnType<typeof createAgentNamesSync>;

function storage(): KV | undefined {
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
}
// Safe mode (ADR-0114) never syncs.
export const agentNamesSync: AgentNamesSync = createAgentNamesSync({
  store: { snapshot: latestNames, apply: (n) => applyAgentNames(n), subscribe: subscribeAgentNames },
  kv: SAFE ? undefined : storage(),
  safe: SAFE,
});

/** Another tab of this browser signing in as someone else stops this window's syncing at once. */
export function initAgentNamesSync() {
  namesTab.watch(agentNamesSync, latestNames);
  window.addEventListener('storage', (e) => { if (e.key === null || e.key === TAG_KEY) agentNamesSync.tagChanged(); });
}
