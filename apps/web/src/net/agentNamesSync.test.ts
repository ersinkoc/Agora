// ADR-0140: the names a person gave agents kept the same on their devices through the hub's opaque `agent_names` value.
import { MAX_AGENT_KEY } from './agentNames';
import { describe, expect, it } from 'vitest';
import { CommandError } from './live';
import type { Entry, Names } from './agentNames';
import type { SyncAsk } from '../themes/sync';
import { FORMAT_KEY, TAG_KEY, type NamesStore, createAgentNamesSync, isOlderForNames, mergeNames, readNames, valueOf } from './agentNamesSync';

function memory(init: Record<string, string> = {}) {
  const m = new Map(Object.entries(init));
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => { m.set(k, v); }, removeItem: (k: string) => { m.delete(k); }, m };
}
const decode = (b: Uint8Array) => new TextDecoder().decode(b);
const names = (o: Record<string, [string, number]>): Map<string, Entry> => new Map(Object.entries(o).map(([id, [name, at]]) => [id, { name, at }]));
const plain = (n: Names) => Object.fromEntries([...n].map(([id, e]) => [id, [e.name, e.at]]));

// A hub keeping one person's `agent_names` value with its version and tag, as `user_settings.rs` does.
const HUB_MAX_BYTES = 256 * 1024; // ADR-0140, independent of the client limit.
let people = 0;
function fakeHub(init?: Record<string, unknown>, tag = (++people).toString(16).padStart(32, '0')) {
  const h: { value: Uint8Array; version: number; calls: string[]; keys: string[] } = { value: init ? new TextEncoder().encode(JSON.stringify(init)) : new Uint8Array(), version: init ? 1 : 0, calls: [] as string[], keys: [] as string[] };
  const ask: SyncAsk = async (body) => {
    if ('userSettingsGet' in body) { h.calls.push('get'); h.keys.push(body.userSettingsGet.key); return { userSettings: { key: 'agent_names', value: h.value, version: h.version, tag } }; }
    h.calls.push('set');
    const s = body.userSettingsSet;
    h.keys.push(s.key);
    if (s.value.length > HUB_MAX_BYTES) throw new CommandError('settings.too_large', { max: String(HUB_MAX_BYTES) });
    if (s.baseVersion !== h.version) throw new CommandError('settings.stale', { version: String(h.version) });
    h.value = s.value;
    h.version += 1;
    return { userSettings: { key: 'agent_names', value: s.value, version: h.version, tag } };
  };
  return { h, ask, json: () => JSON.parse(decode(h.value)) as { names: Record<string, { name: string; at: number }> } };
}
// A device: its own storage and names, a sync engine, and timers it runs by hand.
function device(opts: { kv?: ReturnType<typeof memory>; now?: () => number; held?: Map<string, Entry> } = {}) {
  const kv = opts.kv ?? memory();
  let held: Map<string, Entry> = opts.held ?? new Map();
  const subs = new Set<() => void>();
  const store: NamesStore = {
    snapshot: () => held,
    apply: (n) => { held = new Map(n); subs.forEach((s) => s()); },
    subscribe: (cb) => { subs.add(cb); return () => { subs.delete(cb); }; },
  };
  const timers: { fire: () => void; ms: number }[] = [];
  const sync = createAgentNamesSync({
    store, kv, now: opts.now ?? (() => 1_000_000),
    setTimer: (fire, ms) => { const timer = { fire, ms }; timers.push(timer); return timer; },
    clearTimer: (timer) => { const i = timers.findIndex((t) => t === timer); if (i >= 0) timers.splice(i, 1); },
  });
  const rename = (id: string, name: string, at: number) => { held = new Map(held); held.delete(id); held.set(id, { name, at }); subs.forEach((s) => s()); };
  const flush = async () => { while (timers.length) timers.shift()?.fire(); await sync.settled(); };
  return { kv, sync, timers, names: () => held, rename, flush };
}

describe('the value', () => {
  it('counts Unicode characters when shortening names and bounds ids independently', () => {
    const id = 'n/' + 'a'.repeat(254);
    const prefix = '😀'.repeat(39);
    const r = readNames(JSON.stringify({ [FORMAT_KEY]: 1, names: {
      [id]: { name: prefix + 'A', at: -1 },
      ['n/' + 'a'.repeat(MAX_AGENT_KEY) ]: { name: 'Too long an id', at: 1 },
      'n/b': { name: prefix + 'AB', at: 'Infinity' },
    } }));
    expect(r.ok && plain(r.remote.names)).toEqual({ [id]: [prefix + 'A', 0], 'n/b': [prefix + '…', 0] });
  });

  it('keeps a name whose key is a 64-character node, a slash and a 256-character agent, and drops one a character longer', () => {
    const key = 'n'.repeat(64) + '/' + 'a'.repeat(256);
    expect(key.length).toBe(MAX_AGENT_KEY);
    const r = readNames(JSON.stringify({ [FORMAT_KEY]: 1, names: { [key]: { name: 'Kept', at: 5 }, [key + 'b']: { name: 'Dropped', at: 5 } } }));
    expect(r.ok && plain(r.remote.names)).toEqual({ [key]: ['Kept', 5] });
  });

  it('ignores names in a malformed format without treating it as a future version', () => {
    for (const format of [0, 0.5, 1.5, '1']) {
      const r = readNames(JSON.stringify({ [FORMAT_KEY]: format, names: { 'n/a': { name: 'A', at: 1 } } }));
      expect(r).toEqual({ ok: true, remote: { names: new Map() } });
    }
  });

  it('round trips unknown fields in stable order when a name changes', () => {
    const r = readNames(JSON.stringify({ [FORMAT_KEY]: 1, names: {}, z: { x: 1 }, a: false }));
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    r.remote.names.set('n/a', { name: 'A', at: 5 });
    expect(JSON.stringify(valueOf(r.remote.names, r.remote.extra))).toBe(
      JSON.stringify({ [FORMAT_KEY]: 1, names: { 'n/a': { name: 'A', at: 5 } }, a: false, z: { x: 1 } }),
    );
  });

  it('keeps the newest 500 entries including clears on both read and merge, breaking ties by id', () => {
    const local = names({ 'n/z': ['Z', 2], 'n/old': ['Old', 1], 'n/a': ['A', 2] });
    const remote = new Map<string, Entry>();
    for (let i = 0; i < 498; i++) remote.set('n/' + i, { name: 'B', at: i + 3 });
    remote.set('n/clear', { name: '', at: 501 });
    const expected = new Map(remote);
    expected.set('n/a', { name: 'A', at: 2 });
    const r = readNames(JSON.stringify({ [FORMAT_KEY]: 1, names: Object.fromEntries([...local, ...remote]) }));
    expect(r.ok && r.remote.names).toEqual(expected);
    expect(mergeNames(local, { names: remote })).toEqual(expected);
  });

  it('reads names and marks, cleans every name again, and leaves out what is not one', () => {
    const r = readNames(JSON.stringify({ [FORMAT_KEY]: 1, names: { 'n/a': { name: ' Back\nend ', at: 5 }, 'n/b': { name: '', at: 7 }, 'n/c': { name: 3 }, 'n/d': { name: '\u0000', at: 1 } }, later: { x: 1 } }));
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(plain(r.remote.names)).toEqual({ 'n/a': ['Back end', 5], 'n/b': ['', 7] });
    expect(r.remote.extra).toEqual({ later: { x: 1 } });
    expect(readNames('').ok && readNames('nope').ok).toBe(true);
    expect(readNames(JSON.stringify({ [FORMAT_KEY]: 2, names: {} }))).toEqual({ ok: false, newer: true });
  });

  it('is written in id order, so the same names give the same bytes on every device', () => {
    const a = JSON.stringify(valueOf(names({ 'n/b': ['B', 2], 'n/a': ['A', 1] })));
    const b = JSON.stringify(valueOf(names({ 'n/a': ['A', 1], 'n/b': ['B', 2] })));
    expect(a).toBe(b);
    expect(a.startsWith(`{"${FORMAT_KEY}":1,"names":{"n/a"`)).toBe(true);
  });

  it('merges by agent: the later time wins, the hub on a tie, and a clearing mark beats an older name', () => {
    const local = names({ 'n/a': ['Mine', 10], 'n/b': ['Old', 5], 'n/c': ['Tie mine', 7] });
    const remote = { names: names({ 'n/a': ['Theirs', 9], 'n/b': ['', 6], 'n/c': ['Tie hub', 7], 'n/d': ['New', 1] }) };
    expect(plain(mergeNames(local, remote))).toEqual({ 'n/a': ['Mine', 10], 'n/b': ['', 6], 'n/c': ['Tie hub', 7], 'n/d': ['New', 1] });
  });

  it('believes a time only up to the limit (a device clock far ahead cannot keep its name the newer one)', () => {
    const m = mergeNames(names({ 'n/a': ['Future', 9_999] }), { names: names({ 'n/a': ['Now', 100] }) }, 100);
    expect(plain(m)).toEqual({ 'n/a': ['Now', 100] });
  });
});

describe('two devices of one person', () => {
  it('a name given on one shows on the other at its next read; a clearing reaches it too', async () => {
    const hub = fakeHub();
    const laptop = device();
    const phone = device();
    laptop.sync.attach(hub.ask);
    phone.sync.attach(hub.ask);
    await laptop.sync.settled();
    await phone.sync.settled();
    laptop.rename('n/a', 'Backend fixer', 500);
    await laptop.flush();
    expect(hub.json().names['n/a']).toEqual({ name: 'Backend fixer', at: 500 });
    expect(hub.h.keys.every((k) => k === 'agent_names')).toBe(true);
    await phone.sync.refresh();
    expect(phone.names().get('n/a')?.name).toBe('Backend fixer');

    phone.rename('n/a', '', 600);
    await phone.flush();
    await laptop.sync.refresh();
    expect(laptop.names().get('n/a')).toEqual({ name: '', at: 600 });
  });

  it('two devices writing from the same version: the second reads again, merges and writes both names', async () => {
    const hub = fakeHub();
    const a = device();
    const b = device();
    a.sync.attach(hub.ask);
    b.sync.attach(hub.ask);
    await a.sync.settled();
    await b.sync.settled();
    a.rename('n/a', 'One', 10);
    b.rename('n/b', 'Two', 11);
    await a.flush();
    await b.flush();
    expect(Object.keys(hub.json().names).sort()).toEqual(['n/a', 'n/b']);
    expect(b.names().get('n/a')?.name).toBe('One');
  });

  it('another person signed in to this browser gets their own names, and nothing of the browser\'s goes into theirs', async () => {
    const kv = memory({ [TAG_KEY]: 'f'.repeat(32) });
    const theirs = fakeHub({ [FORMAT_KEY]: 1, names: { 'n/x': { name: 'Theirs', at: 1 } } });
    const d = device({ kv, held: names({ 'n/a': ['Previous person', 5] }) });
    d.sync.attach(theirs.ask);
    await d.sync.settled();
    expect(plain(d.names())).toEqual({ 'n/x': ['Theirs', 1] });
    expect(Object.keys(theirs.json().names)).toEqual(['n/x']);
  });

  it('a value from a newer window is neither read nor written over', async () => {
    const hub = fakeHub({ [FORMAT_KEY]: 2, names: { 'n/a': { name: 'x', at: 1 } } });
    const d = device({ held: names({ 'n/b': ['Mine', 1] }) });
    d.sync.attach(hub.ask);
    await d.sync.settled();
    expect(d.sync.status()).toBe('newer');
    expect(hub.h.calls).toEqual(['get']);
    expect(plain(d.names())).toEqual({ 'n/b': ['Mine', 1] });
  });

  it('a time from a device clock far ahead is written back cut to the hub\'s now plus five minutes', async () => {
    const hub = fakeHub();
    const d = device({ now: () => 1_000, held: names({ 'n/a': ['Ahead', 10_000_000] }) });
    d.sync.attach(hub.ask);
    await d.sync.settled();
    expect(hub.json().names['n/a']?.at).toBe(301_000);
  });
});

describe('an older hub', () => {
  it('that refuses the key, or the command, leaves the names in this browser and is not asked again', async () => {
    expect(isOlderForNames(new CommandError('protocol.invalid_message', { field: 'key' }))).toBe(true);
    expect(isOlderForNames(new CommandError('auth.forbidden', { action: 'None' }))).toBe(true);
    expect(isOlderForNames(new CommandError('settings.stale', { version: '2' }))).toBe(false);
    let calls = 0;
    const ask: SyncAsk = async () => { calls++; throw new CommandError('protocol.invalid_message', { field: 'key' }); };
    const d = device({ held: names({ 'n/a': ['Kept here', 1] }) });
    d.sync.attach(ask);
    await d.sync.settled();
    expect(d.sync.status()).toBe('older');
    d.rename('n/b', 'Also here', 2);
    await d.flush();
    await d.sync.refresh();
    expect(calls).toBe(1);
    expect(plain(d.names())).toEqual({ 'n/a': ['Kept here', 1], 'n/b': ['Also here', 2] });
  });
});

describe('changes while a request is in flight', () => {
  // A replacement attach queues its read behind the first one. Each settled() waits for the work queued at that call.
  it('ignores a late read from the previous connection, including its tag', async () => {
    const d = device({ held: names({ 'n/a': ['Local', 1] }) });
    const first = fakeHub(valueOf(names({ 'n/b': ['Old', 2] })));
    const second = fakeHub(valueOf(new Map()), 'b'.repeat(32));
    d.sync.attach(async (body) => {
      const reply = await first.ask(body);
      d.sync.attach(second.ask);
      return reply;
    });
    await d.sync.settled();
    await d.sync.settled();
    expect(first.h.calls).toEqual(['get']);
    expect(second.h.calls).toEqual(['get', 'set']);
    expect(d.kv.getItem(TAG_KEY)).toBe('b'.repeat(32));
    expect(second.json().names).toEqual({ 'n/a': { name: 'Local', at: 1 } });
    expect(plain(d.names())).toEqual({ 'n/a': ['Local', 1] });
  });

  it('does not disable a new connection when the previous hub rejects the key', async () => {
    const d = device();
    const next = fakeHub(valueOf(names({ 'n/a': ['New', 1] })));
    d.sync.attach(async () => {
      d.sync.attach(next.ask);
      throw new CommandError('protocol.invalid_message', { field: 'key' });
    });
    await d.sync.settled();
    await d.sync.settled();
    expect(next.h.calls).toEqual(['get']);
    expect(d.sync.status()).toBe('synced');
    expect(plain(d.names())).toEqual({ 'n/a': ['New', 1] });
  });

  it('stays local after disconnect whether the pending write succeeds or fails', async () => {
    for (const fail of [false, true]) {
      const d = device({ held: names({ 'n/a': ['Local', 1] }) });
      const hub = fakeHub();
      d.sync.attach(async (body) => {
        if ('userSettingsSet' in body) {
          d.sync.attach(undefined);
          if (fail) throw new CommandError('settings.too_large', {});
        }
        return hub.ask(body);
      });
      await d.sync.settled();
      expect(d.sync.status()).toBe('local');
      expect(hub.h.calls).toEqual(fail ? ['get'] : ['get', 'set']);
      expect(plain(d.names())).toEqual({ 'n/a': ['Local', 1] });
    }
  });

  it('writes an edit made during a write against the acknowledged version', async () => {
    const d = device({ held: names({ 'n/a': ['First', 1] }) });
    const hub = fakeHub();
    const versions: unknown[] = [];
    d.sync.attach(async (body) => {
      if ('userSettingsSet' in body) {
        versions.push(body.userSettingsSet.baseVersion);
        if (versions.length === 1) d.rename('n/a', 'Second', 2);
      }
      return hub.ask(body);
    });
    await d.sync.settled();
    await d.flush();
    expect(versions).toEqual([0, 1]);
    expect(hub.h.calls).toEqual(['get', 'set', 'set']);
    expect(hub.json().names).toEqual({ 'n/a': { name: 'Second', at: 2 } });
  });

  it('stops after three stale retries and recovers on a later refresh', async () => {
    const d = device({ held: names({ 'n/a': ['Mine', 1] }) });
    const hub = fakeHub(valueOf(new Map()));
    let conflicts = 5;
    d.sync.attach(async (body) => {
      if ('userSettingsSet' in body && conflicts > 0) {
        conflicts--;
        hub.h.version++;
      }
      return hub.ask(body);
    });
    await d.sync.settled();
    expect(hub.h.calls).toEqual(['get', 'set', 'get', 'set', 'get', 'set', 'get', 'set']);
    expect(d.sync.status()).toBe('error');
    expect(hub.json().names).toEqual({});
    expect(plain(d.names())).toEqual({ 'n/a': ['Mine', 1] });
    conflicts = 0;
    await d.sync.refresh();
    expect(d.sync.status()).toBe('synced');
    expect(hub.json().names).toEqual({ 'n/a': { name: 'Mine', at: 1 } });
  });
});

describe('settings size and recovery', () => {
  it('keeps an edit one UTF-8 byte over the limit local, then writes exactly 256 KiB', async () => {
    // An unknown field from a newer writer fills the value without requiring an invalid, oversized name.
    const initial = { [FORMAT_KEY]: 1, names: { 'n/a': { name: 'A', at: 1 } }, future: '' };
    const size = new TextEncoder().encode(JSON.stringify(initial)).length;
    initial.future = 'x'.repeat(HUB_MAX_BYTES - size - 1);
    const hub = fakeHub(initial);
    const d = device();
    d.sync.attach(hub.ask);
    await d.sync.settled();
    expect(hub.h.value.length).toBe(HUB_MAX_BYTES - 1);

    // All three names have one UTF-16 code unit. Their UTF-8 lengths are 1, 3 and 2 bytes.
    d.rename('n/a', '€', 2);
    await d.flush();
    expect(d.sync.status()).toBe('too-large');
    expect(hub.h.calls).toEqual(['get']);
    expect(plain(d.names())).toEqual({ 'n/a': ['€', 2] });

    d.rename('n/a', 'é', 3);
    await d.flush();
    expect(d.sync.status()).toBe('synced');
    expect(hub.h.calls).toEqual(['get', 'set']);
    expect(hub.h.value.length).toBe(HUB_MAX_BYTES);
    expect(hub.json()).toEqual({ ...initial, names: { 'n/a': { name: 'é', at: 3 } } });
  });

  it('retries the same edit at the original version after the hub refuses its size', async () => {
    const hub = fakeHub(valueOf(names({ 'n/a': ['Old', 1] })));
    const d = device({ held: names({ 'n/a': ['Mine', 2] }) });
    const versions: unknown[] = [];
    d.sync.attach(async (body) => {
      if ('userSettingsSet' in body) {
        versions.push(body.userSettingsSet.baseVersion);
        if (versions.length === 1) throw new CommandError('settings.too_large', {});
      }
      return hub.ask(body);
    });
    await d.sync.settled();
    expect(d.sync.status()).toBe('too-large');
    expect(versions).toEqual([1]);
    expect(hub.json().names).toEqual({ 'n/a': { name: 'Old', at: 1 } });
    expect(plain(d.names())).toEqual({ 'n/a': ['Mine', 2] });

    d.rename('n/a', 'Mine', 2);
    await d.flush();
    expect(versions).toEqual([1, 1]);
    expect(d.sync.status()).toBe('synced');
    expect(hub.json().names).toEqual({ 'n/a': { name: 'Mine', at: 2 } });
  });

  it('reads again before writing a local edit after the initial read failed', async () => {
    const hub = fakeHub(valueOf(names({ 'n/b': ['Remote', 1] })));
    const d = device();
    let first = true;
    d.sync.attach(async (body) => {
      if (first) { first = false; throw new Error('offline'); }
      return hub.ask(body);
    });
    await d.sync.settled();
    expect(d.sync.status()).toBe('error');
    expect(d.kv.getItem(TAG_KEY)).toBeNull();

    d.rename('n/a', 'Mine', 2);
    await d.flush();
    expect(hub.h.calls).toEqual(['get', 'set']);
    expect(d.sync.status()).toBe('synced');
    expect(plain(d.names())).toEqual({ 'n/a': ['Mine', 2], 'n/b': ['Remote', 1] });
    expect(hub.json().names).toEqual({ 'n/a': { name: 'Mine', at: 2 }, 'n/b': { name: 'Remote', at: 1 } });
  });

  it('stops trying a key refused on write and keeps later edits local', async () => {
    const hub = fakeHub(valueOf(new Map()));
    const d = device({ held: names({ 'n/a': ['First', 1] }) });
    let writes = 0;
    d.sync.attach(async (body) => {
      if ('userSettingsSet' in body) {
        writes++;
        throw new CommandError('protocol.invalid_message', { field: 'key' });
      }
      return hub.ask(body);
    });
    await d.sync.settled();
    expect(d.sync.status()).toBe('older');
    d.rename('n/a', 'Second', 2);
    await d.flush();
    await d.sync.refresh();
    expect(writes).toBe(1);
    expect(hub.h.calls).toEqual(['get']);
    expect(plain(d.names())).toEqual({ 'n/a': ['Second', 2] });
  });
});

describe('pending name changes across tabs and connections', () => {
  it('starts one fresh 1.5 second delay after the last edit, without echoing a read', async () => {
    const d = device();
    const hub = fakeHub(valueOf(names({ 'n/a': ['Remote', 1] })));
    d.sync.attach(hub.ask);
    await d.sync.settled();
    expect(d.timers).toHaveLength(0);

    d.rename('n/a', 'First', 2);
    const first = d.timers[0];
    expect(first?.ms).toBe(1500);
    d.rename('n/a', 'Last', 3);
    expect(d.timers.map((t) => t.ms)).toEqual([1500]);
    expect(d.timers[0]).not.toBe(first);
    d.sync.attach(hub.ask);
    expect(d.timers).toHaveLength(1);
    expect(hub.h.calls).toEqual(['get']);
    await d.flush();
    expect(hub.h.calls).toEqual(['get', 'set']);
    expect(hub.json().names).toEqual({ 'n/a': { name: 'Last', at: 3 } });
  });

  it('cancels the pending edit when another tab switches person and resumes on a new connection', async () => {
    const kv = memory();
    const d = device({ kv });
    const first = fakeHub(valueOf(new Map()));
    d.sync.attach(first.ask);
    await d.sync.settled();
    d.rename('n/a', 'Pending', 1);
    d.sync.tagChanged(); // The same person still owns the store.
    expect(d.timers).toHaveLength(1);

    const other = device({ kv });
    const second = fakeHub(valueOf(names({ 'n/b': ['Other', 2] })));
    other.sync.attach(second.ask);
    await other.sync.settled();
    d.sync.tagChanged();
    expect(d.sync.status()).toBe('paused');
    expect(d.timers).toHaveLength(0);
    d.rename('n/a', 'Local', 3);
    await d.flush();
    await d.sync.refresh();
    expect(first.h.calls).toEqual(['get']);
    expect(plain(d.names())).toEqual({ 'n/a': ['Local', 3] });

    d.sync.attach(undefined);
    d.sync.attach(first.ask);
    await d.sync.settled();
    expect(d.sync.status()).toBe('synced');
    expect(first.h.calls).toEqual(['get', 'get']);
    expect(second.h.calls).toEqual(['get']);
    expect(plain(d.names())).toEqual({});
    expect(plain(other.names())).toEqual({ 'n/b': ['Other', 2] });
  });

  it('rechecks the stored tag when the timer fires before the storage event arrives', async () => {
    const d = device();
    const hub = fakeHub(valueOf(new Map()));
    d.sync.attach(hub.ask);
    await d.sync.settled();
    d.rename('n/a', 'Pending', 1);
    d.kv.setItem(TAG_KEY, 'f'.repeat(32));
    await d.flush();
    expect(d.sync.status()).toBe('paused');
    expect(hub.h.calls).toEqual(['get']);
    expect(plain(d.names())).toEqual({ 'n/a': ['Pending', 1] });
  });

  it('checks for a changed tag before scheduling an edit or starting a refresh', async () => {
    for (const action of ['edit', 'refresh']) {
      const d = device();
      const hub = fakeHub(valueOf(new Map()));
      d.sync.attach(hub.ask);
      await d.sync.settled();
      d.kv.setItem(TAG_KEY, 'f'.repeat(32));
      if (action === 'edit') d.rename('n/a', 'Local', 1);
      else await d.sync.refresh();
      expect(d.sync.status()).toBe('paused');
      expect(d.timers).toHaveLength(0);
      expect(hub.h.calls).toEqual(['get']);
    }
  });

  it('cancels the timer on disconnect and merges the unsent edit on reconnect', async () => {
    const d = device();
    const hub = fakeHub(valueOf(new Map()));
    d.sync.attach(hub.ask);
    await d.sync.settled();
    d.rename('n/a', 'Pending', 1);
    expect(d.timers).toHaveLength(1);
    d.sync.attach(undefined);
    expect(d.timers).toHaveLength(0);
    expect(hub.h.calls).toEqual(['get']);
    d.sync.attach(hub.ask);
    await d.sync.settled();
    expect(hub.h.calls).toEqual(['get', 'get', 'set']);
    expect(hub.json().names).toEqual({ 'n/a': { name: 'Pending', at: 1 } });
  });
});
