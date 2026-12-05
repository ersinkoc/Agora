// ADR-0157: a person's project list (`projectList.ts`) kept the same on their devices through the hub's `projects` value.
import { describe, expect, it } from 'vitest';
import { CommandError } from './live';
import type { SyncAsk } from '../themes/sync';
import { CLOCK_SLACK_MS } from '../themes/sync';
import { FORMAT_KEY, type ProjectEntry } from './projectList';
import { createProjectsSync } from './projectsSync';
import type { ListStore } from './settingsSync';

const decode = (b: Uint8Array) => new TextDecoder().decode(b);
const memory = () => { const m = new Map<string, string>(); return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => { m.set(k, v); }, removeItem: (k: string) => { m.delete(k); } }; };
const entry = (name: string, at: number): ProjectEntry => ({ name, folders: [{ node: 'mac', path: `/src/${name}` }], pinned: false, at });
const mark = (at: number): ProjectEntry => ({ name: '', folders: [], pinned: false, at, removed: true });

// A hub keeping one person's `projects` value with its version and tag, as `user_settings.rs` does.
let people = 0;
function fakeHub(opts: { refuseKey?: boolean; init?: Record<string, unknown> } = {}, tag = (++people).toString(16).padStart(32, '0')) {
  const h: { value: Uint8Array; version: number; keys: string[] } = { value: opts.init ? new TextEncoder().encode(JSON.stringify(opts.init)) : new Uint8Array(), version: opts.init ? 1 : 0, keys: [] };
  const ask: SyncAsk = async (body) => {
    if ('userSettingsGet' in body) {
      h.keys.push(body.userSettingsGet.key);
      if (opts.refuseKey) throw new CommandError('protocol.invalid_message', { field: 'key' });
      return { userSettings: { key: 'projects', value: h.value, version: h.version, tag } };
    }
    const s = body.userSettingsSet;
    h.keys.push(s.key);
    if (s.baseVersion !== h.version) throw new CommandError('settings.stale', { version: String(h.version) });
    h.value = s.value;
    h.version += 1;
    return { userSettings: { key: 'projects', value: s.value, version: h.version, tag } };
  };
  return { h, ask, json: () => JSON.parse(decode(h.value)) as Record<string, unknown> & { projects: Record<string, Record<string, unknown>> } };
}
// A device: its own list, a sync engine, and timers it runs by hand.
function device(held: Map<string, ProjectEntry> = new Map()) {
  let items = held;
  const subs = new Set<() => void>();
  const store: ListStore<ProjectEntry> = {
    snapshot: () => items,
    apply: (n) => { items = new Map(n); subs.forEach((s) => s()); },
    subscribe: (cb) => { subs.add(cb); return () => { subs.delete(cb); }; },
  };
  const timers: (() => void)[] = [];
  const sync = createProjectsSync({ store, kv: memory(), now: () => 1_000_000, setTimer: (f) => { timers.push(f); return f; }, clearTimer: (t) => { const i = timers.indexOf(t as () => void); if (i >= 0) timers.splice(i, 1); } });
  const set = (id: string, e: ProjectEntry) => { items = new Map(items); items.delete(id); items.set(id, e); subs.forEach((s) => s()); };
  const flush = async () => { while (timers.length) timers.shift()?.(); await sync.settled(); };
  return { sync, items: () => items, set, flush };
}

describe('two devices of one person', () => {
  it('a project added on one shows on the other at its next read, and its removal reaches it too', async () => {
    const hub = fakeHub();
    const laptop = device();
    const phone = device();
    laptop.sync.attach(hub.ask);
    phone.sync.attach(hub.ask);
    await laptop.flush();
    await phone.flush();
    laptop.set('p1', entry('Agora', 100));
    await laptop.flush();
    expect(hub.h.keys.every((k) => k === 'projects')).toBe(true);
    expect(hub.json()[FORMAT_KEY]).toBe(1);
    expect(hub.json().projects.p1).toMatchObject({ name: 'Agora', at: 100 });
    await phone.sync.refresh();
    expect(phone.items().get('p1')).toMatchObject({ name: 'Agora', at: 100 });
    phone.set('p1', mark(200));
    await phone.flush();
    await laptop.sync.refresh();
    expect(laptop.items().get('p1')).toMatchObject({ removed: true, at: 200 });
    expect(laptop.sync.status()).toBe('synced');
  });

  it('two devices writing from the same version: the second reads again, merges and writes both projects', async () => {
    const hub = fakeHub();
    const a = device();
    const b = device();
    a.sync.attach(hub.ask);
    b.sync.attach(hub.ask);
    await a.flush();
    await b.flush();
    a.set('pa', entry('A', 10));
    b.set('pb', entry('B', 11));
    await a.flush();
    await b.flush();
    expect(Object.keys(hub.json().projects).sort()).toEqual(['pa', 'pb']);
  });

  it('a time from a clock far ahead is written back cut to the hub\'s now plus five minutes', async () => {
    const hub = fakeHub();
    const d = device(new Map([['p1', entry('Far', 9_000_000_000)]]));
    d.sync.attach(hub.ask);
    await d.flush();
    expect(hub.json().projects.p1?.at).toBe(1_000_000 + CLOCK_SLACK_MS);
  });

  it('a value from a newer window is neither read nor written over', async () => {
    const hub = fakeHub({ init: { [FORMAT_KEY]: 2, projects: { x: { y: 1 } } } });
    const d = device(new Map([['p1', entry('Mine', 5)]]));
    d.sync.attach(hub.ask);
    await d.flush();
    expect(d.sync.status()).toBe('newer');
    expect(hub.json()).toEqual({ [FORMAT_KEY]: 2, projects: { x: { y: 1 } } });
  });
});

describe('an older hub', () => {
  it('that refuses the key leaves the list in this browser, says nothing and is not asked again', async () => {
    const hub = fakeHub({ refuseKey: true });
    const d = device(new Map([['p1', entry('Mine', 5)]]));
    d.sync.attach(hub.ask);
    await d.flush();
    expect(d.sync.status()).toBe('older');
    expect(d.items().get('p1')).toMatchObject({ name: 'Mine' });
    d.set('p2', entry('Two', 6));
    await d.flush();
    expect(hub.h.keys).toEqual(['projects']);
  });
});
