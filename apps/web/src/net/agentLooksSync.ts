// ADR-0140 Amendment A: only this person's view follows their devices; the hub keeps opaque bytes.
import { agentLooksTab, latestAgentLooks, applyAgentLooks, subscribeAgentLooks, agentLooksReadIssue, readAgentLooks, trimAgentLooks, type LookEntry } from './agentLooks';
import { SAFE } from '../plugins/safe';
import { MAX_BYTES, createKeyedSync, isObject, isOlderForKey, mergeByTime, type KeyedCodec, type ListStore, type Raw, type Read, type SyncEnv } from './settingsSync';

export const SETTINGS_KEY = 'agent_looks';
export const FORMAT_KEY = 'agora-agent-looks';
export const FORMAT = 1;
export const TAG_KEY = 'agora.agentLooks.sync.tag.v1';
export interface RemoteLooks { looks: Map<string, LookEntry>; extra?: Raw }
export type ReadLooks = { ok: true; remote: RemoteLooks } | { ok: false; newer: true } | { ok: false; tooLarge: true };

export function readLooks(text: string): ReadLooks {
  if (text.length > MAX_BYTES || new TextEncoder().encode(text).length > MAX_BYTES) return { ok: false, tooLarge: true };
  const nothing: ReadLooks = { ok: true, remote: { looks: new Map() } };
  let value: unknown;
  try { value = text ? JSON.parse(text) : undefined; } catch { return nothing; }
  if (!isObject(value)) return nothing;
  const format = value[FORMAT_KEY];
  if (typeof format !== 'number' || !Number.isInteger(format) || format < 1) return nothing;
  if (format > FORMAT) return { ok: false, newer: true };
  // Keep the browser and wire namespaces separate; unknown wire fields never become browser format fields.
  const parsed = readAgentLooks(JSON.stringify({ v: 1, looks: isObject(value.looks) ? value.looks : {} }));
  if (parsed.issue) return { ok: false, tooLarge: true };
  const extra = Object.fromEntries(Object.keys(value).filter(k => k !== FORMAT_KEY && k !== 'looks').sort().map(k => [k, value[k]]));
  return { ok: true, remote: { looks: parsed.looks, ...(Object.keys(extra).length ? { extra } : {}) } };
}

/** Canonical entry order retains unknown entry fields without granting them any rendering meaning. */
export function valueOf(looks: ReadonlyMap<string, LookEntry>, extra?: Raw): Raw {
  const sorted = [...looks].sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0);
  const entries = sorted.map(([agent, entry]) => [agent, {
    id: entry.id, at: entry.at,
    ...Object.fromEntries(Object.keys(entry).filter(k => k !== 'id' && k !== 'at').sort().map(k => [k, entry[k]])),
  }]);
  const fields = Object.fromEntries(Object.keys(extra ?? {}).filter(k => k !== FORMAT_KEY && k !== 'looks').sort().map(k => [k, extra![k]]));
  return { [FORMAT_KEY]: FORMAT, looks: Object.fromEntries(entries), ...fields };
}

export function mergeLooks(local: ReadonlyMap<string, LookEntry>, remote: RemoteLooks, limit = Number.MAX_SAFE_INTEGER): Map<string, LookEntry> {
  return mergeByTime(local, { items: remote.looks, ...(remote.extra ? { extra: remote.extra } : {}) }, Math.floor(limit), trimAgentLooks);
}
const LOOKS: KeyedCodec<LookEntry> = {
  key: SETTINGS_KEY, tagKey: TAG_KEY,
  read(text): Read<LookEntry> { const r = readLooks(text); return r.ok ? { ok: true, remote: { items: r.remote.looks, ...(r.remote.extra ? { extra: r.remote.extra } : {}) } } : r; },
  value: valueOf,
  merge: (local, remote, limit) => mergeLooks(local, { looks: remote.items, ...(remote.extra ? { extra: remote.extra } : {}) }, limit),
  same: (a, b) => JSON.stringify(valueOf(a)) === JSON.stringify(valueOf(b)),
};
export type LooksStore = ListStore<LookEntry>;
export type LooksSyncEnv = SyncEnv<LookEntry>;
export const isOlderForLooks = isOlderForKey;
export const createAgentLooksSync = (env: LooksSyncEnv) => createKeyedSync(LOOKS, env);
type KV = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
function storage(): KV | undefined { try { return typeof window === 'undefined' ? undefined : window.localStorage; } catch { return undefined; } }
export const agentLooksSync = createAgentLooksSync({
  store: {
    snapshot: latestAgentLooks,
    apply: items => applyAgentLooks(items),
    replace: items => applyAgentLooks(items, undefined, true),
    blocked: () => { const issue = agentLooksReadIssue(); return issue === 'newer' || issue === 'too-large' ? issue : undefined; },
    subscribe: subscribeAgentLooks,
  },
  kv: SAFE ? undefined : storage(), safe: SAFE,
});
export function initAgentLooksSync(): void {
  agentLooksTab.watch(agentLooksSync);
  window.addEventListener('storage', event => { if (event.key === null || event.key === TAG_KEY) agentLooksSync.tagChanged(); });
  window.addEventListener('focus', () => { void agentLooksSync.refresh(); });
}
