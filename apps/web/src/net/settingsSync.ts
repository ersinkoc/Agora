// Keeping one of a person's keyed lists the same on all their devices through the hub's opaque `UserSettings` value (ADR-0113 decision 6):
// the agent names/looks (ADR-0140, `agentNamesSync.ts`, `agentLooksSync.ts`) and the project list (ADR-0157, `projectsSync.ts`). The hub keeps one value per person and
// key and never reads it; this window writes it and checks every entry in it again on load.
//
// Merging, on every read: by entry, the later `at` wins, the hub's on a tie (two devices never write their own over each other's); a time
// is believed only up to the hub's now plus five minutes. A value of a newer format is neither read nor written over. A value with another
// person's tag (two people signing in to one browser in turn) replaces what this browser holds, and nothing of this browser's goes into it.
// An older hub, which refuses the key or the command, leaves the list in this browser, as before.
import { hubNow } from './hubClock';
import { type SyncAsk, isOlderHub } from '../themes/sync';
import { CLOCK_SLACK_MS } from '../themes/sync';

/** The hub's cap per person and key (ADR-0113 decision 6). */
export const MAX_BYTES = 256 * 1024;
/** How long after the last change the window writes to the hub. */
export const DEBOUNCE_MS = 1500;

export type Raw = Record<string, unknown>;
export const isObject = (v: unknown): v is Raw => typeof v === 'object' && v !== null && !Array.isArray(v);

/** What a read of the hub's value found: its entries and the fields this window does not know, written back as they were. */
export interface Remote<E> { items: Map<string, E>; extra?: Raw }
export type Read<E> = { ok: true; remote: Remote<E> } | { ok: false; newer: true } | { ok: false; tooLarge: true };

/** One keyed list: how its value is read, written and merged. All pure. */
export interface KeyedCodec<E> {
  /** The `UserSettings` key. */
  key: string;
  /** The browser key of the tag of the person whose list this browser last synced with (`UserSettingsValue.tag`). */
  tagKey: string;
  read(text: string): Read<E>;
  value(items: ReadonlyMap<string, E>, extra?: Raw): Raw;
  /** The union of this browser's list and the hub's, every time cut back to `limit`. */
  merge(local: ReadonlyMap<string, E>, remote: Remote<E>, limit: number): Map<string, E>;
  same(a: ReadonlyMap<string, E>, b: ReadonlyMap<string, E>): boolean;
}

type KV = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
/** Where the list is kept in this browser (a stand-in in tests). */
export interface ListStore<E> {
  snapshot(): ReadonlyMap<string, E>;
  apply(items: ReadonlyMap<string, E>): void | boolean;
  /** A known different person must not inherit previous-person metadata or a protected previous-person cache. */
  replace?(items: ReadonlyMap<string, E>): void | boolean;
  /** A protected local format can be tagged/read from the hub, but cannot be merged or overwritten for the same person. */
  blocked?(): 'newer' | 'too-large' | undefined;
  subscribe(cb: () => void): () => void;
}
export interface SyncEnv<E> {
  store: ListStore<E>;
  kv?: KV;
  safe?: boolean;
  maxBytes?: number;
  debounceMs?: number;
  now?: () => number;
  setTimer?: (f: () => void, ms: number) => unknown;
  clearTimer?: (t: unknown) => void;
}
export type SyncStatus = 'safe' | 'local' | 'older' | 'syncing' | 'synced' | 'too-large' | 'newer' | 'error' | 'paused';

const num = (v: unknown) => (typeof v === 'number' ? v : typeof v === 'string' ? Number(v) : typeof v === 'object' && v !== null && 'toNumber' in v ? (v as { toNumber: () => number }).toNumber() : 0);
const codeOf = (e: unknown) => (typeof (e as { code?: unknown })?.code === 'string' ? (e as { code: string }).code : '');

/** A hub that does not keep this key refuses it as `protocol.invalid_message` naming `key`; one from before any settings refuses the
 *  command (`isOlderHub`). Either way the list stays in this browser. */
export function isOlderForKey(e: unknown): boolean {
  if (isOlderHub(e)) return true;
  const params = (e as { params?: Record<string, string> })?.params ?? {};
  return codeOf(e) === 'protocol.invalid_message' && params.field === 'key';
}

/** A merge by entry: the later `at` wins, the hub's on a tie; every time cut back to `limit`. `trim` bounds the result. */
export function mergeByTime<E extends { at: number }>(local: ReadonlyMap<string, E>, remote: Remote<E>, limit: number, trim: (m: Map<string, E>) => Map<string, E>): Map<string, E> {
  const cut = (e: E): E => (e.at > limit ? { ...e, at: limit } : e);
  const out = new Map<string, E>();
  for (const [id, e] of local) out.set(id, cut(e));
  for (const [id, r] of remote.items) {
    const theirs = cut(r);
    const mine = out.get(id);
    if (!mine || theirs.at >= mine.at) out.set(id, theirs);
  }
  return trim(out);
}

export function createKeyedSync<E>(codec: KeyedCodec<E>, env: SyncEnv<E>) {
  const setTimer = env.setTimer ?? ((f, ms) => setTimeout(f, ms));
  const clearTimer = env.clearTimer ?? ((t) => clearTimeout(t as ReturnType<typeof setTimeout>));
  const debounceMs = env.debounceMs ?? DEBOUNCE_MS;
  const now = env.now ?? hubNow;
  let visitTag: string | undefined;
  const readTag = () => { try { return env.kv?.getItem(codec.tagKey) ?? visitTag; } catch { return visitTag; } };
  const writeTag = (tag: string) => { visitTag = tag; try { env.kv?.setItem(codec.tagKey, tag); } catch { /* holds for this visit */ } };
  let foreign = false;
  let mine: string | undefined;
  let paused = false;
  let ask: SyncAsk | undefined;
  let hub = false;
  let older = false;
  let version = 0;
  let remoteText: string | undefined;
  let remote: Remote<E> | undefined;
  let status: SyncStatus = env.safe ? 'safe' : 'local';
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
    const here = replace ? new Map<string, E>() : env.store.snapshot();
    // A snapshot can discover a protected or readable cache before that tab's storage event arrives.
    const blocked = env.store.blocked?.();
    if (blocked && !replace) { status = blocked; return; }
    const merged = codec.merge(here, remote, now() + CLOCK_SLACK_MS);
    if (replace || !codec.same(here, merged)) {
      applying = true;
      try {
        const applied = replace && env.store.replace ? env.store.replace(merged) : env.store.apply(merged);
        if (applied === false) { status = env.store.blocked?.() ?? 'error'; return; }
      } finally { applying = false; }
    }
    const text = JSON.stringify(codec.value(merged, remote.extra));
    if (text === remoteText) { status = 'synced'; return; }
    if (new TextEncoder().encode(text).length > (env.maxBytes ?? MAX_BYTES)) { status = 'too-large'; return; }
    status = 'syncing';
    try {
      const r = (await currentAsk({ userSettingsSet: { key: codec.key, value: new TextEncoder().encode(text), baseVersion: version } })).userSettings;
      if (gen !== attachGen) return;
      version = num(r?.version);
      remoteText = text;
      const again = codec.read(text);
      remote = again.ok ? again.remote : remote;
      status = env.store.blocked?.() ?? 'synced';
    } catch (e) {
      if (gen !== attachGen) return;
      const code = codeOf(e);
      if (code === 'settings.stale' && attempt < 3) { await pull(attempt + 1, gen); return; }
      if (isOlderForKey(e)) { older = true; status = 'older'; return; }
      status = code === 'settings.too_large' ? 'too-large' : 'error';
    }
  }

  async function pull(attempt = 0, gen = attachGen): Promise<void> {
    if (!active() || !ask || pauseIfClaimed() || gen !== attachGen) return;
    const currentAsk = ask;
    status = 'syncing';
    let r: { value?: Uint8Array | null; version?: unknown; tag?: string | null } | null | undefined;
    try { r = (await currentAsk({ userSettingsGet: { key: codec.key } })).userSettings; } catch (e) {
      if (!active() || !ask || pauseIfClaimed() || gen !== attachGen) return;
      if (isOlderForKey(e)) { older = true; status = 'older'; } else status = 'error';
      return;
    }
    if (!active() || !ask || pauseIfClaimed() || gen !== attachGen) return;
    const raw = r?.value;
    const text = raw && ArrayBuffer.isView(raw) ? new TextDecoder().decode(raw) : '';
    const tag = typeof r?.tag === 'string' && r.tag ? r.tag : 'untagged';
    if (pauseIfClaimed()) return;
    if (mine === undefined) {
      const kept = readTag();
      foreign = kept !== undefined && kept !== tag;
      writeTag(tag);
    }
    mine = tag;
    const read = codec.read(text);
    if (!read.ok) {
      if (foreign && env.store.replace) {
        applying = true;
        try { env.store.replace(new Map()); } finally { applying = false; }
        foreign = false;
      }
      remote = undefined; status = 'tooLarge' in read ? 'too-large' : 'newer'; return;
    }
    version = num(r?.version);
    remoteText = text;
    remote = read.remote;
    await push(attempt, gen);
  }

  const changed = () => {
    if (applying || !active() || pauseIfClaimed()) return;
    if (timer !== undefined) clearTimer(timer);
    const blocked = env.store.blocked?.();
    if (blocked) { timer = undefined; status = blocked; return; }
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
    /** Another tab changed whose store this browser is (the tag key): this window stops when it is no longer this person's. */
    tagChanged() { pauseIfClaimed(); },
    /** Reads again (the window came back into view, the link came back): another device may have changed the list. */
    refresh() { if (active()) void run(() => pull()); return chain; },
    /** Settles every read and write started so far (tests). */
    settled: () => chain,
  };
}
