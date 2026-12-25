// t-13484: what the person has read is the same in all their windows, through the hub's opaque `read_marks` value, with few writes.
import { afterEach, describe, expect, it } from 'vitest';
import { CommandError } from './live';
import type { SyncAsk } from '../themes/sync';
import { createReadMarksSync, FORMAT_KEY, MAX_MARKS, type Mark, readMarks, SETTLE_MS } from './readMarks';
import { dismiss, dismissedIds } from './dismissed';

afterEach(() => readMarks.reset());

const NOW = 1_000_000;
function fakeHub(init?: Record<string, unknown>) {
  const h = { text: init ? JSON.stringify(init) : '', version: init ? 1 : 0, sets: 0, tag: 'me', keys: new Set<string>(), refuses: undefined as Error | undefined };
  const ask: SyncAsk = async (body) => {
    if (h.refuses) throw h.refuses;
    const value = (text: string) => ({ userSettings: { key: 'read_marks', value: new TextEncoder().encode(text), version: h.version, tag: h.tag } });
    if ('userSettingsGet' in body) { h.keys.add(body.userSettingsGet.key); return value(h.text); }
    const s = body.userSettingsSet;
    h.keys.add(s.key);
    if (s.baseVersion !== h.version) throw new CommandError('settings.stale', { version: String(h.version) });
    h.text = new TextDecoder().decode(s.value); h.version += 1; h.sets += 1;
    return value(h.text);
  };
  return { h, ask };
}
function device(now = () => NOW) {
  const kept = new Map<string, string>();
  let held: ReadonlyMap<string, Mark> = new Map();
  const subs = new Set<() => void>();
  const timers: { f: () => void; ms: number }[] = [];
  const set = (n: ReadonlyMap<string, Mark>) => { held = n; subs.forEach((s) => s()); };
  const sync = createReadMarksSync({
    store: { snapshot: () => held, apply: set, subscribe: (cb) => { subs.add(cb); return () => { subs.delete(cb); }; } }, now,
    kv: { getItem: (k) => kept.get(k) ?? null, setItem: (k, v) => { kept.set(k, v); }, removeItem: (k) => { kept.delete(k); } },
    setTimer: (f, ms) => { const t = { f, ms }; timers.push(t); return t; }, clearTimer: (t) => { timers.splice(timers.indexOf(t as never), 1); },
  });
  return { sync, timers, held: () => Object.fromEntries([...held].map(([k, e]) => [k, e.at])),
    mark: (k: string, at: number) => set(new Map(held).set(k, { at })), unmark: (k: string) => { const n = new Map(held); n.delete(k); set(n); },
    settle: async () => { while (timers.length) timers.shift()?.f(); await sync.settled(); } };
}

describe('read marks on the hub', () => {
  it('reach the person\'s other window, several looks in one write', async () => {
    const { h, ask } = fakeHub();
    const [desk, phone] = [device(), device()];
    desk.sync.attach(ask); phone.sync.attach(ask);
    await desk.sync.settled(); await phone.sync.settled();
    expect(h.sets).toBe(1); // the first window writes the empty value's format; the second finds it
    phone.mark('seen n/a', 10); phone.mark('seen n/b', 20); phone.mark('cleared n/c', 30);
    expect(phone.timers.map((t) => t.ms)).toEqual([SETTLE_MS]);
    await phone.settle();
    expect(h.sets).toBe(2);
    expect(JSON.parse(h.text)).toEqual({ [FORMAT_KEY]: 1, seen: { 'n/a': 10, 'n/b': 20 }, cleared: { 'n/c': 30 } });
    await desk.sync.refresh();
    expect(desk.held()).toEqual({ 'seen n/a': 10, 'seen n/b': 20, 'cleared n/c': 30 });
    expect([h.sets, [...h.keys]]).toEqual([2, ['read_marks']]);
  });

  it('do not send a look that was taken back, and send at once when asked', async () => {
    const { h, ask } = fakeHub({ [FORMAT_KEY]: 1, seen: {}, cleared: {} });
    const d = device();
    d.sync.attach(ask); await d.sync.settled();
    d.mark('seen n/a', 10); d.unmark('seen n/a');
    await d.settle();
    expect(h.sets).toBe(0);
    d.mark('seen n/a', 11);
    await d.sync.refresh();
    expect(h.sets).toBe(1);
    await d.settle(); // the timer that still waited finds nothing to say
    expect(h.sets).toBe(1);
  });

  it('of one person never reach the next one who signs in to this browser, nor does a look that still waited', async () => {
    const [mine, theirs] = [fakeHub(), fakeHub({ [FORMAT_KEY]: 1, seen: { 'n/z': 7 }, cleared: {} })];
    theirs.h.tag = 'you';
    const d = device();
    d.sync.attach(mine.ask); await d.sync.settled();
    const before = mine.h.sets;
    d.mark('seen n/a', 10); d.mark('cleared n/b', 11);
    d.sync.attach(undefined);
    expect(d.timers).toEqual([]);
    d.sync.attach(theirs.ask); await d.settle();
    expect(d.held()).toEqual({ 'seen n/z': 7 });
    expect([mine.h.sets - before, theirs.h.sets]).toEqual([0, 0]);
  });

  it('keep the later of two times, never a clearing lost to a look, and nothing far ahead of the hub\'s clock', async () => {
    const { h, ask } = fakeHub({ [FORMAT_KEY]: 1, seen: { 'n/a': 50, 'n/z': 9e15 }, cleared: { 'n/a': 5 }, later: [1] });
    const d = device();
    d.mark('seen n/a', 40);
    d.sync.attach(ask); await d.sync.settled();
    expect(d.held()).toEqual({ 'seen n/a': 50, 'seen n/z': NOW + 300_000, 'cleared n/a': 5 });
    expect(JSON.parse(h.text).later).toEqual([1]);
  });

  it('stay in the window where the hub is older or the value newer, and are read again whole on load', async () => {
    const older = fakeHub(); older.h.refuses = new CommandError('protocol.invalid_message', { field: 'key' });
    const d = device();
    d.mark('seen n/a', 1); d.sync.attach(older.ask); await d.sync.settled();
    expect([d.sync.status(), d.held()]).toEqual(['older', { 'seen n/a': 1 }]);
    const newer = fakeHub({ [FORMAT_KEY]: 2, seen: { 'n/b': 1 } });
    d.sync.attach(newer.ask); await d.sync.settled(); await d.settle();
    expect([d.sync.status(), newer.h.sets, d.held()]).toEqual(['newer', 0, { 'seen n/a': 1 }]);
    const many = Object.fromEntries(Array.from({ length: MAX_MARKS + 5 }, (_, i) => [`n/${i}`, i + 1]));
    const big = device(); big.sync.attach(fakeHub({ [FORMAT_KEY]: 1, seen: { ...many, '': 5, 'n/x': 'no' }, cleared: { 'n/0': 1 } }).ask); await big.sync.settled();
    expect(Object.keys(big.held())).toHaveLength(MAX_MARKS + 1);
    expect(big.held()['seen n/0']).toBeUndefined();
  });
});

describe('the window\'s own marks', () => {
  it('say who was looked at since when, and hide what another window cleared', () => {
    readMarks.add('seen', ['n/a'], 100);
    expect([readMarks.seenSince('n/a', 100), readMarks.seenSince('n/a', 101), readMarks.seenSince('n/b', 1)]).toEqual([true, false, false]);
    readMarks.takeBack(['n/a', 'n/b']);
    expect(readMarks.seenSince('n/a', 1)).toBe(false);
    readMarks.add('cleared', ['n/closed'], 5);
    expect(dismissedIds().has('n/closed')).toBe(true);
    dismiss(['n/here']);
    expect([...dismissedIds()].sort()).toEqual(['n/closed', 'n/here']);
    expect(readMarks.cleared().sort()).toEqual(['n/closed', 'n/here']);
    // Another person's marks take their place: only what was cleared in this browser stays hidden.
    readMarks.reset();
    expect([...dismissedIds()]).toEqual(['n/here']);
  });
});
