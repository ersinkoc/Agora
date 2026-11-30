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
import { type Entry, type Names, agentNamesSnapshot, applyAgentNames, cleanAgentName, subscribeAgentNames, trimAgentNames } from './agentNames';
import { hubNow } from './hubClock';
import { SAFE } from '../plugins/safe';
import { CLOCK_SLACK_MS, type SyncAsk, isOlderHub } from '../themes/sync';

export const SETTINGS_KEY = 'agent_names';
export const FORMAT_KEY = 'agora-agent-names';
export const FORMAT = 1;
/** The hub's cap per person and key (ADR-0113 decision 6). */
export const MAX_BYTES = 256 * 1024;
/** The tag of the person whose names this browser last synced with (`UserSettingsValue.tag`). */
export const TAG_KEY = 'agora.agentNames.sync.tag.v1';
/** How long after the last change the window writes to the hub. */
export const DEBOUNCE_MS = 1500;

type Raw = Record<string, unknown>;
const isObject = (v: unknown): v is Raw => typeof v === 'object' && v !== null && !Array.isArray(v);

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
      if (!isObject(e) || id.length > 256 || typeof e.name !== 'string') continue;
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
  const cut = (e: Entry): Entry => (e.at > limit ? { name: e.name, at: limit } : e);
  const out = new Map<string, Entry>();
  for (const [id, e] of local) out.set(id, cut(e));
  for (const [id, r] of remote.names) {
    const theirs = cut(r);
    const mine = out.get(id);
    if (!mine || theirs.at >= mine.at) out.set(id, theirs);
  }
  return trimAgentNames(out);
}

const same = (a: Names, b: Names) => a.size === b.size && [...a].every(([id, e]) => { const o = b.get(id); return !!o && o.name === e.name && o.at === e.at; });

type KV = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
/** Where the names are kept in this browser (agentNames.ts; a stand-in in tests). */
export interface NamesStore { snapshot(): Names; apply(names: Names): void; subscribe(cb: () => void): () => void }
export interface NamesSyncEnv {
  store: NamesStore;
  kv?: KV;
  safe?: boolean;
  maxBytes?: number;
  debounceMs?: number;
  now?: () => number;
  setTimer?: (f: () => void, ms: number) => unknown;
  clearTimer?: (t: unknown) => void;
}
export type NamesSyncStatus = 'safe' | 'local' | 'older' | 'syncing' | 'synced' | 'too-large' | 'newer' | 'error' | 'paused';

const num = (v: unknown) => (typeof v === 'number' ? v : typeof v === 'string' ? Number(v) : typeof v === 'object' && v !== null && 'toNumber' in v ? (v as { toNumber: () => number }).toNumber() : 0);
const codeOf = (e: unknown) => (typeof (e as { code?: unknown })?.code === 'string' ? (e as { code: string }).code : '');
/** A hub that does not keep this key (one from before ADR-0140) refuses it as `protocol.invalid_message` naming `key`; one from before
 *  any settings refuses the command (`isOlderHub`). Either way the names stay in this browser. */
export function isOlderForNames(e: unknown): boolean {
  if (isOlderHub(e)) return true;
  const params = (e as { params?: Record<string, string> })?.params ?? {};
  return codeOf(e) === 'protocol.invalid_message' && params.field === 'key';
}

export function createAgentNamesSync(env: NamesSyncEnv) {
  const setTimer = env.setTimer ?? ((f, ms) => setTimeout(f, ms));
  const clearTimer = env.clearTimer ?? ((t) => clearTimeout(t as ReturnType<typeof setTimeout>));
  const debounceMs = env.debounceMs ?? DEBOUNCE_MS;
  const now = env.now ?? hubNow;
  const readTag = () => { try { return env.kv?.getItem(TAG_KEY) ?? undefined; } catch { return undefined; } };
  const writeTag = (tag: string) => { try { env.kv?.setItem(TAG_KEY, tag); } catch { /* holds for this visit */ } };
  let foreign = false;
  let mine: string | undefined;
  let paused = false;
  let ask: SyncAsk | undefined;
  let hub = false;
  let older = false;
  let version = 0;
  let remoteText: string | undefined;
  let remote: RemoteNames | undefined;
  let status: NamesSyncStatus = env.safe ? 'safe' : 'local';
  let timer: unknown;
  let applying = false;
  let attachGen = 0;
  let chain: Promise<void> = Promise.resolve();
  const claimedElsewhere = () => { const stored = readTag(); return mine !== undefined && stored !== undefined && stored !== mine; };
  const pauseIfClaimed = () => {
    if (paused || !claimedElsewhere()) return paused;
    paused = true;
    if (timer !== undefined) { clearTimer(timer); timer = undefined; }
    status = 'paused';
    return true;
  };
  const active = () => !env.safe && !!ask && !older && !paused;
  const run = (f: () => Promise<void>) => { chain = chain.then(f, f); return chain; };

  async function push(attempt: number, gen = attachGen): Promise<void> {
    if (!active() || !remote || !ask || pauseIfClaimed() || gen !== attachGen) return;
    const currentAsk = ask;
    const replace = foreign;
    foreign = false;
    const here = replace ? new Map<string, Entry>() : env.store.snapshot();
    const merged = mergeNames(here, remote, now() + CLOCK_SLACK_MS);
    if (replace || !same(env.store.snapshot(), merged)) {
      applying = true;
      try { env.store.apply(merged); } finally { applying = false; }
    }
    const text = JSON.stringify(valueOf(merged, remote.extra));
    if (text === remoteText) { status = 'synced'; return; }
    if (new TextEncoder().encode(text).length > (env.maxBytes ?? MAX_BYTES)) { status = 'too-large'; return; }
    status = 'syncing';
    try {
      const r = (await currentAsk({ userSettingsSet: { key: SETTINGS_KEY, value: new TextEncoder().encode(text), baseVersion: version } })).userSettings;
      if (gen !== attachGen) return;
      version = num(r?.version);
      remoteText = text;
      const again = readNames(text);
      remote = again.ok ? again.remote : remote;
      status = 'synced';
    } catch (e) {
      if (gen !== attachGen) return;
      const code = codeOf(e);
      if (code === 'settings.stale' && attempt < 3) { await pull(attempt + 1, gen); return; }
      if (isOlderForNames(e)) { older = true; status = 'older'; return; }
      status = code === 'settings.too_large' ? 'too-large' : 'error';
    }
  }

  async function pull(attempt = 0, gen = attachGen): Promise<void> {
    if (!active() || !ask || pauseIfClaimed() || gen !== attachGen) return;
    const currentAsk = ask;
    status = 'syncing';
    let r: { value?: Uint8Array | null; version?: unknown; tag?: string | null } | null | undefined;
    try { r = (await currentAsk({ userSettingsGet: { key: SETTINGS_KEY } })).userSettings; } catch (e) {
      if (!active() || !ask || pauseIfClaimed() || gen !== attachGen) return;
      if (isOlderForNames(e)) { older = true; status = 'older'; } else status = 'error';
      return;
    }
    if (!active() || !ask || pauseIfClaimed() || gen !== attachGen) return;
    const raw = r?.value;
    const text = raw && ArrayBuffer.isView(raw) ? new TextDecoder().decode(raw) : '';
    const read = readNames(text);
    if (!read.ok) { remote = undefined; status = 'newer'; return; }
    version = num(r?.version);
    remoteText = text;
    remote = read.remote;
    const tag = typeof r?.tag === 'string' && r.tag ? r.tag : 'untagged';
    if (pauseIfClaimed()) return;
    if (mine === undefined) {
      const kept = readTag();
      foreign = kept !== undefined && kept !== tag;
      writeTag(tag);
    }
    mine = tag;
    await push(attempt, gen);
  }

  const changed = () => {
    if (applying || !active() || pauseIfClaimed()) return;
    if (timer !== undefined) clearTimer(timer);
    timer = setTimer(() => { timer = undefined; void run(() => (remote ? push(0) : pull())); }, debounceMs);
  };
  env.store.subscribe(changed);

  return {
    status: () => status,
    /** The hub this window is connected to (`undefined`: none). A new connection reads first. */
    attach(next: SyncAsk | undefined, hasHub = !!next) {
      if (next === ask && hasHub === hub) return;
      attachGen++;
      ask = next;
      hub = hasHub;
      older = false;
      remote = undefined;
      remoteText = undefined;
      version = 0;
      mine = undefined;
      paused = false;
      if (timer !== undefined) { clearTimer(timer); timer = undefined; }
      status = env.safe ? 'safe' : !hub ? 'local' : 'syncing';
      if (active()) void run(() => pull());
    },
    /** Another tab changed whose store this browser is (`TAG_KEY`): this window stops when it is no longer this person's. */
    tagChanged() { pauseIfClaimed(); },
    /** Reads again (the window came back into view, the link came back): another device may have changed a name. */
    refresh() { if (active()) void run(() => pull()); return chain; },
    /** Settles every read and write started so far (tests). */
    settled: () => chain,
  };
}
export type AgentNamesSync = ReturnType<typeof createAgentNamesSync>;

function storage(): KV | undefined {
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
}
// Safe mode (ADR-0114) never syncs.
export const agentNamesSync: AgentNamesSync = createAgentNamesSync({
  store: { snapshot: agentNamesSnapshot, apply: (n) => applyAgentNames(n), subscribe: subscribeAgentNames },
  kv: SAFE ? undefined : storage(),
  safe: SAFE,
});

/** Another tab of this browser signing in as someone else stops this window's syncing at once. */
export function initAgentNamesSync() {
  window.addEventListener('storage', (e) => { if (e.key === null || e.key === TAG_KEY) agentNamesSync.tagChanged(); });
}
