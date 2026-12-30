import { beforeEach, describe, expect, it } from 'vitest';
import { CommandError } from './live';
import { AGENT_LOOKS_KEY, agentChoiceOf, agentLooksSnapshot, latestAgentLooks, applyAgentLooks, resetAgentLooks, setAgentChoice, type LookEntry } from './agentLooks';
import { SETTINGS_KEY, FORMAT_KEY, TAG_KEY, createAgentLooksSync, mergeLooks, readLooks, valueOf, type LooksStore } from './agentLooksSync';
import { MAX_BYTES } from './settingsSync';
import type { SyncAsk } from '../themes/sync';

const looks = (items: Record<string, [string, number]>) => new Map<string, LookEntry>(Object.entries(items).map(([agent, [id, at]]) => [agent, { id, at }]));
const plain = (items: ReadonlyMap<string, LookEntry>) => Object.fromEntries(items);
function memory(initial: Record<string, string> = {}) {
  const data = new Map(Object.entries(initial));
  return { getItem: (key: string) => data.get(key) ?? null, setItem: (key: string, value: string) => { data.set(key, value); }, removeItem: (key: string) => { data.delete(key); } };
}
function hub(initial: Record<string, unknown> = valueOf(new Map()), tag = 'person-a') {
  let bytes: Uint8Array = new TextEncoder().encode(JSON.stringify(initial)), version = 1;
  const calls: string[] = [], keys: string[] = [];
  const ask: SyncAsk = async body => {
    if ('userSettingsGet' in body) { calls.push('get'); keys.push(body.userSettingsGet.key); return { userSettings: { key: SETTINGS_KEY, value: bytes, version, tag } }; }
    const request = body.userSettingsSet; calls.push('set'); keys.push(request.key);
    if (request.value.length > MAX_BYTES) throw new CommandError('settings.too_large', { max: String(MAX_BYTES) });
    if (request.baseVersion !== version) throw new CommandError('settings.stale', { version: String(version) });
    bytes = request.value; version++;
    return { userSettings: { key: SETTINGS_KEY, value: bytes, version, tag } };
  };
  return { ask, calls, keys, json: () => JSON.parse(new TextDecoder().decode(bytes)) as { looks: Record<string, LookEntry>; [key: string]: unknown } };
}
function device(initial = new Map<string, LookEntry>(), kv = memory(), safe = false) {
  let held = initial, blocked: 'newer' | 'too-large' | undefined, metadata = 'local metadata', replacements = 0;
  const subscribers = new Set<() => void>(), timers: { fire: () => void }[] = [];
  const emit = () => subscribers.forEach(fn => fn());
  const store: LooksStore = {
    snapshot: () => held,
    apply: items => { held = new Map(items); emit(); return true; },
    replace: items => { held = new Map(items); metadata = ''; blocked = undefined; replacements++; emit(); return true; },
    blocked: () => blocked,
    subscribe: fn => { subscribers.add(fn); return () => { subscribers.delete(fn); }; },
  };
  const sync = createAgentLooksSync({ store, kv, safe, now: () => 1000,
    setTimer: fire => { const timer = { fire }; timers.push(timer); return timer; },
    clearTimer: timer => { const index = timers.indexOf(timer as { fire: () => void }); if (index >= 0) timers.splice(index, 1); },
  });
  return { sync, kv, store, timers, entries: () => held, metadata: () => metadata, replacements: () => replacements,
    choose(agent: string, id: string, at: number) { held = new Map(held); held.set(agent, { id, at }); emit(); },
    protect(issue: 'newer' | 'too-large' | undefined) { blocked = issue; emit(); },
    async flush() { while (timers.length) timers.shift()!.fire(); await sync.settled(); },
  };
}
beforeEach(() => resetAgentLooks());

describe('agent look wire data', () => {
  it('keeps safe unknown IDs and extra data, rejects supplied assets and malformed times', () => {
    const source = { [FORMAT_KEY]: 1, looks: {
      'n/future': { id: 'character:future-drawing', at: 20, later: { x: 1 } },
      'n/reset': { id: '', at: 30 }, 'n/kind': { id: 'character:kind', at: 15 },
      'n/url': { id: 'https://example.invalid/icon.svg', at: 20 }, 'n/svg': { id: '<svg/>', at: 20 },
      'n/time': { id: 'character:cat', at: 1.5 },
    }, future: { value: 7 }, v: 'wire extra, not browser format' };
    const read = readLooks(JSON.stringify(source)); expect(read.ok).toBe(true); if (!read.ok) return;
    expect([...read.remote.looks.keys()]).toEqual(['n/future', 'n/reset', 'n/kind']);
    expect(read.remote.looks.get('n/future')?.later).toEqual({ x: 1 });
    expect(valueOf(read.remote.looks, read.remote.extra)).toMatchObject({ future: { value: 7 }, v: source.v });
    expect(applyAgentLooks(read.remote.looks, memory())).toBe(true);
    expect(agentChoiceOf('n/future')).toBeUndefined();
    expect(agentLooksSnapshot().get('n/future')?.id).toBe('character:future-drawing');
  });
  it('does not read newer or oversized values', () => {
    expect(readLooks(JSON.stringify({ [FORMAT_KEY]: 2, looks: {} }))).toEqual({ ok: false, newer: true });
    expect(readLooks('x'.repeat(MAX_BYTES + 1))).toEqual({ ok: false, tooLarge: true });
    for (const format of [0, 1.5, '1']) expect(readLooks(JSON.stringify({ [FORMAT_KEY]: format, looks: {} }))).toEqual({ ok: true, remote: { looks: new Map() } });
  });
  it('uses the hub on ties, integral clock bounds and a deterministic 500-entry limit', () => {
    const local = looks({ 'n/a': ['character:cat', 20], 'n/clock': ['character:snail', 999999] });
    const merged = mergeLooks(local, { looks: looks({ 'n/a': ['emoji:pilot', 20] }) }, 100.75);
    expect(merged.get('n/a')?.id).toBe('emoji:pilot'); expect(merged.get('n/clock')?.at).toBe(100);
    const many = looks(Object.fromEntries(Array.from({ length: 501 }, (_, i) => [`n/${i}`, ['', i]])));
    expect(mergeLooks(many, { looks: new Map() }).size).toBe(500);
    expect(mergeLooks(many, { looks: new Map() }).has('n/0')).toBe(false);
  });
});

describe('per-person look sync', () => {
  it('keeps an explicit reset made before the first hub read returns, even with no local choice yet', async () => {
    const server = hub(valueOf(looks({ 'n/a': ['character:cat', 10] }))), kv = memory();
    let release!: () => void, requested!: () => void;
    const waiting = new Promise<void>(resolve => { release = resolve; });
    const started = new Promise<void>(resolve => { requested = resolve; });
    const ask: SyncAsk = async body => {
      if ('userSettingsGet' in body) { requested(); await waiting; }
      return server.ask(body);
    };
    const sync = createAgentLooksSync({ kv, now: () => 1000, store: {
      snapshot: () => latestAgentLooks(kv), apply: items => applyAgentLooks(items, kv), subscribe: () => () => {},
    } });
    sync.attach(ask); await started;
    const wrote = setAgentChoice('n/a', '', kv, 20);
    release(); await sync.settled();
    expect(wrote).toBe(true);
    expect(agentChoiceOf('n/a')).toBeUndefined();
    expect(agentLooksSnapshot().get('n/a')).toEqual({ id: '', at: 20 });
    expect(server.json().looks['n/a']).toEqual({ id: '', at: 20 });
    sync.attach(undefined);
  });
  it('merges two devices and stale writes, then propagates a reset without reviving it', async () => {
    const server = hub(), a = device(looks({ 'n/a': ['character:cat', 10] })), b = device(looks({ 'n/b': ['emoji:pilot', 20] }));
    a.sync.attach(server.ask); b.sync.attach(server.ask); await Promise.all([a.sync.settled(), b.sync.settled()]);
    await a.sync.refresh(); await b.sync.refresh();
    expect(plain(a.entries())).toEqual(plain(b.entries()));
    expect(server.json().looks).toEqual({ 'n/a': { id: 'character:cat', at: 10 }, 'n/b': { id: 'emoji:pilot', at: 20 } });
    a.choose('n/a', '', 30); await a.flush(); b.choose('n/b', 'character:snail', 40); await b.flush(); await a.sync.refresh();
    expect(server.json().looks['n/a']?.id).toBe(''); expect(b.entries().get('n/a')?.id).toBe('');
    expect(a.entries().get('n/b')?.id).toBe('character:snail');
    expect(server.keys.every(key => key === SETTINGS_KEY)).toBe(true);
  });
  it('retains future IDs/fields from the hub while another agent changes', async () => {
    const server = hub({ [FORMAT_KEY]: 1, looks: { 'n/future': { id: 'character:later', at: 10, extra: 7 } }, later: { x: true } });
    const d = device(); d.sync.attach(server.ask); await d.sync.settled(); d.choose('n/known', 'character:cat', 20); await d.flush();
    expect(server.json()).toMatchObject({ looks: { 'n/future': { id: 'character:later', at: 10, extra: 7 } }, later: { x: true } });
  });
  it('neither overwrites a newer remote format nor mixes previous-person entries into it', async () => {
    const payload = { [FORMAT_KEY]: 2, looks: { 'n/theirs': { id: 'character:future', at: 20 } } };
    const server = hub(payload, 'person-b'), d = device(looks({ 'n/mine': ['character:cat', 10] }), memory({ [TAG_KEY]: 'person-a' }));
    d.sync.attach(server.ask); await d.sync.settled();
    expect(d.sync.status()).toBe('newer'); expect(server.calls).toEqual(['get']); expect(server.json()).toEqual(payload);
    expect(d.entries().size).toBe(0); expect(d.metadata()).toBe(''); expect(d.kv.getItem(TAG_KEY)).toBe('person-b');
  });
  it.each(['newer', 'too-large'] as const)('protects a same-person local %s cache, including queued writes', async issue => {
    const server = hub(), d = device(looks({ 'n/a': ['character:cat', 10] }));
    d.sync.attach(server.ask); await d.sync.settled(); const before = server.json(), count = server.calls.length;
    d.choose('n/a', 'character:snail', 20); expect(d.timers.length).toBe(1); d.protect(issue); await d.flush(); await d.sync.refresh();
    expect(d.sync.status()).toBe(issue); expect(server.json()).toEqual(before); expect(server.calls.slice(count)).not.toContain('set');
  });
  it.each(['newer', 'too-large'] as const)('does not upload when snapshot discovers a %s cache before its storage event', async issue => {
    const payload = { [FORMAT_KEY]: 1 }, server = hub(payload), d = device();
    const snapshot = d.store.snapshot;
    d.store.snapshot = () => { d.protect(issue); return snapshot(); };
    d.sync.attach(server.ask); await d.sync.settled();
    expect(d.sync.status()).toBe(issue);
    expect(server.calls).toEqual(['get']);
    expect(server.json()).toEqual(payload);
  });
  it.each(['newer', 'too-large'] as const)('reads a %s cache again when its bytes became readable before the storage event', async issue => {
    const server = hub(), d = device(looks({ 'n/a': ['character:cat', 10] }));
    d.protect(issue);
    const snapshot = d.store.snapshot;
    d.store.snapshot = () => { d.protect(undefined); return snapshot(); };
    d.sync.attach(server.ask); await d.sync.settled();
    expect(d.sync.status()).toBe('synced');
    expect(server.json().looks['n/a']?.id).toBe('character:cat');
  });
  it('replaces another person’s protected cache and metadata before merging', async () => {
    const server = hub(valueOf(looks({ 'n/theirs': ['emoji:pilot', 20] })), 'person-b');
    const d = device(looks({ 'n/mine': ['character:cat', 10] }), memory({ [TAG_KEY]: 'person-a' })); d.protect('newer');
    d.sync.attach(server.ask); await d.sync.settled();
    expect(plain(d.entries())).toEqual({ 'n/theirs': { id: 'emoji:pilot', at: 20 } });
    expect(d.replacements()).toBe(1); expect(d.metadata()).toBe(''); expect(server.json().looks['n/mine']).toBeUndefined();
  });
  it.each(['absent', 'denied'] as const)('remembers the previous person when browser storage is %s', async storage => {
    const d = device(looks({ 'n/mine': ['character:cat', 10] }));
    const denied = { getItem() { throw Error('denied'); }, setItem() { throw Error('denied'); }, removeItem() { throw Error('denied'); } };
    const sync = createAgentLooksSync({ store: d.store, kv: storage === 'denied' ? denied : undefined, now: () => 1000 });
    const a = hub(), b = hub(valueOf(looks({ 'n/theirs': ['emoji:pilot', 20] })), 'person-b');
    sync.attach(a.ask); await sync.settled();
    sync.attach(undefined); sync.attach(b.ask); await sync.settled();
    expect(plain(d.entries())).toEqual({ 'n/theirs': { id: 'emoji:pilot', at: 20 } });
    expect(b.json().looks['n/mine']).toBeUndefined();
    expect(d.metadata()).toBe('');
    sync.attach(undefined);
  });
  it('pauses if another tab claims the cache before a storage event arrives', async () => {
    const server = hub(), d = device(); d.sync.attach(server.ask); await d.sync.settled(); const count = server.calls.length;
    d.kv.setItem(TAG_KEY, 'person-b'); d.choose('n/a', 'character:cat', 20); await d.flush(); await d.sync.refresh();
    expect(d.sync.status()).toBe('paused'); expect(server.calls.length).toBe(count);
  });
  it('binds the person even when the remote format is newer, so an old tab cannot reclaim another person’s store', async () => {
    const server = hub({ [FORMAT_KEY]: 2, looks: {} }), d = device(looks({ 'n/a': ['character:cat', 10] }));
    d.sync.attach(server.ask); await d.sync.settled(); expect(d.sync.status()).toBe('newer');
    expect(d.kv.getItem(TAG_KEY)).toBe('person-a'); const count = server.calls.length;
    d.kv.setItem(TAG_KEY, 'person-b'); d.choose('n/a', 'character:snail', 20); await d.flush(); await d.sync.refresh();
    expect(d.sync.status()).toBe('paused'); expect(server.calls.length).toBe(count);
  });
  it('keeps safe mode and older hubs local without repeated requests', async () => {
    const initial = looks({ 'n/a': ['character:cat', 10] }); let calls = 0;
    const ask: SyncAsk = async () => { calls++; throw new CommandError('protocol.invalid_message', { field: 'key' }); };
    const safe = device(initial, memory(), true); safe.sync.attach(ask); await safe.sync.settled(); expect(calls).toBe(0);
    const old = device(initial); old.sync.attach(ask); await old.sync.settled(); old.choose('n/a', '', 20); await old.flush(); await old.sync.refresh();
    expect(old.sync.status()).toBe('older'); expect(calls).toBe(1); expect(old.entries().get('n/a')?.id).toBe('');
  });
});

describe('browser cache application', () => {
  it('preserves local unknown fields and a future cache, but clears previous-person metadata on replacement', () => {
    const raw = JSON.stringify({ v: 1, looks: { 'n/a': { id: 'character:cat', at: 10 } }, futureLocal: 'kept here' });
    const kv = memory({ [AGENT_LOOKS_KEY]: raw });
    expect(applyAgentLooks(looks({ 'n/b': ['character:snail', 20] }), kv)).toBe(true);
    expect(JSON.parse(kv.getItem(AGENT_LOOKS_KEY)!)).toMatchObject({ futureLocal: 'kept here' });
    const future = JSON.stringify({ v: 2, looks: {}, secretOldPerson: 'not merged' }); kv.setItem(AGENT_LOOKS_KEY, future); resetAgentLooks();
    expect(applyAgentLooks(looks({ 'n/x': ['character:cat', 30] }), kv)).toBe(false); expect(kv.getItem(AGENT_LOOKS_KEY)).toBe(future);
    expect(applyAgentLooks(looks({ 'n/theirs': ['emoji:pilot', 40] }), kv, true)).toBe(true);
    expect(JSON.parse(kv.getItem(AGENT_LOOKS_KEY)!)).toEqual({ v: 1, looks: { 'n/theirs': { id: 'emoji:pilot', at: 40 } } });
  });
});
