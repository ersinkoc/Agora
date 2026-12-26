// @vitest-environment jsdom
// ADR-0113 ("frame colours are kept the same on a person's devices"): the colours chosen for machines and projects kept the same on
// the person's devices through the hub's opaque `frame_colours` value.
import { beforeEach, describe, expect, it } from 'vitest';
import { CommandError } from './live';
import type { SyncAsk } from '../themes/sync';
import { CLOCK_SLACK_MS, themeSync } from '../themes/sync';
import { FRAME_COLOUR_AT_KEY, frameColourTimes, resetFrameColourTimes, stampFrameColour } from './frameColourAt';
import { chooseMachineColour, machineColourChoices, setMachineColourChoices } from './machineColour';
import { chooseProjectColour, projectColourChoices, setProjectColourChoices } from './projectColour';
import {
  FORMAT_KEY, MAX_PER_KIND, TAG_KEY, attachFrameColours, createFrameColoursSync, entriesOf, frameColoursSync, mergeColours, readColours, splitEntries, valueOf,
  type FrameEntries, type FrameEntry,
} from './frameColoursSync';
import { MAX_BYTES } from './settingsSync';

function memory(init: Record<string, string> = {}) {
  const m = new Map(Object.entries(init));
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => { m.set(k, v); }, removeItem: (k: string) => { m.delete(k); }, m };
}
const decode = (b: Uint8Array) => new TextDecoder().decode(b);
const entries = (o: Record<string, [FrameEntry['colour'], number]>): Map<string, FrameEntry> => new Map(Object.entries(o).map(([id, [colour, at]]) => [id, { colour, at }]));
const plain = (n: FrameEntries) => Object.fromEntries([...n].map(([id, e]) => [id, [e.colour, e.at]]));
it('carries project colours and removal marks across a repository move while machine ids stay exact', () => {
  const old = 'github.com/ersinkoc/agora#root';
  const current = 'github.com/agorawing/agora#root';
  const read = readColours(JSON.stringify({
    [FORMAT_KEY]: 1,
    machines: { [old]: { colour: 'sky', at: 15 } },
    projects: { [current]: { colour: '', at: 10 }, [old]: { colour: 'violet', at: 25 } },
  }));
  if (!read.ok) throw new Error('read');
  expect(plain(read.remote.items)).toEqual({ ['m:' + old]: ['sky', 15], ['p:' + current]: ['', 10] });
  const local = entries({ ['p:' + old]: ['violet', 5] });
  expect(plain(mergeColours(local, read.remote))).toEqual({ ['m:' + old]: ['sky', 15], ['p:' + current]: ['', 10] });
});

type Value = { machines: Record<string, { colour: string; at: number }>; projects: Record<string, { colour: string; at: number }> };

// A hub keeping one person's `frame_colours` value with its version and tag, as `user_settings.rs` does.
let people = 0;
function fakeHub(init?: Record<string, unknown>, tag = (++people).toString(16).padStart(32, '0')) {
  const h: { value: Uint8Array; version: number; calls: string[]; keys: string[] } = { value: init ? new TextEncoder().encode(JSON.stringify(init)) : new Uint8Array(), version: init ? 1 : 0, calls: [], keys: [] };
  const ask: SyncAsk = async (body) => {
    if ('userSettingsGet' in body) { h.calls.push('get'); h.keys.push(body.userSettingsGet.key); return { userSettings: { key: 'frame_colours', value: h.value, version: h.version, tag } }; }
    h.calls.push('set');
    const s = body.userSettingsSet;
    h.keys.push(s.key);
    if (s.value.length > MAX_BYTES) throw new CommandError('settings.too_large', { max: String(MAX_BYTES) });
    if (s.baseVersion !== h.version) throw new CommandError('settings.stale', { version: String(h.version) });
    h.value = s.value;
    h.version += 1;
    return { userSettings: { key: 'frame_colours', value: s.value, version: h.version, tag } };
  };
  return { h, ask, json: () => JSON.parse(decode(h.value)) as Value };
}
// A device: its own storage and choices, a sync engine, and timers it runs by hand.
function device(opts: { kv?: ReturnType<typeof memory>; now?: () => number; held?: Map<string, FrameEntry> } = {}) {
  const kv = opts.kv ?? memory();
  let held: Map<string, FrameEntry> = opts.held ?? new Map();
  const subs = new Set<() => void>();
  const sync = createFrameColoursSync({
    store: { snapshot: () => held, apply: (n) => { held = new Map(n); subs.forEach((s) => s()); }, subscribe: (cb) => { subs.add(cb); return () => { subs.delete(cb); }; } },
    kv,
    now: opts.now ?? (() => 1_000_000),
    setTimer: (f) => { timers.push(f); return f; },
    clearTimer: (t) => { const i = timers.indexOf(t as () => void); if (i >= 0) timers.splice(i, 1); },
  });
  const timers: (() => void)[] = [];
  const choose = (id: string, colour: FrameEntry['colour'], at: number) => { held = new Map(held); held.set(id, { colour, at }); subs.forEach((s) => s()); };
  const flush = async () => { while (timers.length) timers.shift()?.(); await sync.settled(); };
  return { kv, sync, held: () => held, choose, flush };
}

describe('the value', () => {
  it('reads colours and marks of both maps, and leaves out an unknown colour, a long id and a wrong shape', () => {
    const r = readColours(JSON.stringify({
      [FORMAT_KEY]: 1,
      machines: { a: { colour: 'teal', at: 5 }, b: { colour: '', at: 7 }, c: { colour: 'rose', at: 1 }, d: 3, ['x'.repeat(201)]: { colour: 'sky', at: 1 } },
      projects: { p: { colour: 'violet', at: 9 } },
      later: { x: 1 },
    }));
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(plain(r.remote.items)).toEqual({ 'm:a': ['teal', 5], 'm:b': ['', 7], 'p:p': ['violet', 9] });
    expect(r.remote.extra?.later).toEqual({ x: 1 });
    expect(readColours('').ok && readColours('nope').ok && readColours('[]').ok).toBe(true);
    expect(readColours(JSON.stringify({ [FORMAT_KEY]: 2, machines: {} }))).toEqual({ ok: false, newer: true });
  });

  it('counts an id in bytes: 200 are read, 201 are not, and a two-byte letter counts twice', () => {
    const r = readColours(JSON.stringify({
      [FORMAT_KEY]: 1,
      machines: { ['x'.repeat(200)]: { colour: 'sky', at: 1 }, ['x'.repeat(201)]: { colour: 'sky', at: 2 }, ['é'.repeat(100)]: { colour: 'teal', at: 3 }, ['é'.repeat(101)]: { colour: 'teal', at: 4 } },
    }));
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect([...r.remote.items.keys()].map((k) => k.length).sort((a, b) => a - b)).toEqual([102, 202]);
  });

  it('is written in code point order, so the same choices give the same bytes on every device', () => {
    const a = JSON.stringify(valueOf(entries({ 'm:b': ['sky', 2], 'm:a': ['teal', 1], 'p:z': ['mint', 3] })));
    const b = JSON.stringify(valueOf(entries({ 'p:z': ['mint', 3], 'm:a': ['teal', 1], 'm:b': ['sky', 2] })));
    expect(a).toBe(b);
    expect(a.startsWith(`{"${FORMAT_KEY}":1,"machines":{"a"`)).toBe(true);
  });

  it('writes back what it could not read, unless this browser has a choice for that id; fields of a later version stay', () => {
    const r = readColours(JSON.stringify({ [FORMAT_KEY]: 1, machines: { odd: { colour: 'rose', at: 4 }, mine: { colour: 'rose', at: 4 } }, later: 1 }));
    if (!r.ok) throw new Error('read');
    const out = valueOf(entries({ 'm:mine': ['teal', 9] }), r.remote.extra) as unknown as Value & { later: number };
    expect(out.machines.odd).toEqual({ colour: 'rose', at: 4 });
    expect(out.machines.mine).toEqual({ colour: 'teal', at: 9 });
    expect(out.later).toBe(1);
    expect(Object.keys(out).some((k) => k.includes('unread'))).toBe(false);
  });

  it('keeps the newest entries of each map past the cap, marks included', () => {
    const many = new Map<string, FrameEntry>();
    for (let i = 0; i < MAX_PER_KIND + 5; i++) many.set(`m:${i}`, { colour: 'teal', at: i + 1 });
    many.set('p:one', { colour: 'sky', at: 1 });
    const m = mergeColours(many, { items: new Map() });
    expect([...m.keys()].filter((k) => k.startsWith('m:')).length).toBe(MAX_PER_KIND);
    expect(m.has('m:0')).toBe(false);
    expect(m.has(`m:${MAX_PER_KIND + 4}`)).toBe(true);
    expect(m.has('p:one')).toBe(true);
  });
});

describe('the merge (pure)', () => {
  it('is by id: the later time wins, the hub on a tie, and a removal mark beats an older colour', () => {
    const local = entries({ 'm:a': ['teal', 10], 'm:b': ['sky', 5], 'm:c': ['mint', 7], 'p:x': ['violet', 3] });
    const remote = { items: entries({ 'm:a': ['violet', 9], 'm:b': ['', 6], 'm:c': ['teal', 7], 'm:d': ['sky', 1], 'p:x': ['', 2] }) };
    expect(plain(mergeColours(local, remote))).toEqual({ 'm:a': ['teal', 10], 'm:b': ['', 6], 'm:c': ['teal', 7], 'm:d': ['sky', 1], 'p:x': ['violet', 3] });
  });

  it('a machine and a project with the same id stay two entries', () => {
    const m = mergeColours(entries({ 'm:same': ['teal', 1] }), { items: entries({ 'p:same': ['sky', 1] }) });
    expect(plain(m)).toEqual({ 'm:same': ['teal', 1], 'p:same': ['sky', 1] });
  });

  it('believes a time only up to the limit (a device clock far ahead cannot keep its colour the newer one)', () => {
    const m = mergeColours(entries({ 'm:a': ['teal', 9_999] }), { items: entries({ 'm:a': ['sky', 100] }) }, 100);
    expect(plain(m)).toEqual({ 'm:a': ['sky', 100] });
  });

  it('resolves removals in both directions, including a tie with a saved colour', () => {
    const local = entries({ 'm:a': ['', 11], 'p:a': ['', 10], 'm:b': ['sky', 10], 'p:b': ['', 9] });
    const remote = { items: entries({ 'm:a': ['teal', 10], 'p:a': ['teal', 10], 'm:b': ['', 10], 'p:b': ['violet', 10] }) };
    const merged = mergeColours(local, remote);
    expect(plain(merged)).toEqual({ 'm:a': ['', 11], 'p:a': ['teal', 10], 'm:b': ['', 10], 'p:b': ['violet', 10] });
    expect(mergeColours(merged, remote)).toEqual(merged);
  });

  it('cuts both clocks before comparing, including unpaired entries, without rewriting either input', () => {
    const local = entries({ 'm:a': ['teal', 500], 'm:b': ['', 101], 'p:c': ['mint', 99] });
    const remote = { items: entries({ 'm:a': ['', 200], 'p:b': ['sky', 101], 'p:c': ['teal', 100] }) };
    const left = plain(local);
    const right = plain(remote.items);
    expect(plain(mergeColours(local, remote, 100))).toEqual({
      'm:a': ['', 100], 'm:b': ['', 100], 'p:b': ['sky', 100], 'p:c': ['teal', 100],
    });
    expect(plain(local)).toEqual(left);
    expect(plain(remote.items)).toEqual(right);
  });

  it('trims after merging, with a separate 250-entry budget per kind and removal marks kept on tied clocks', () => {
    const local = new Map<string, FrameEntry>();
    const remote = { items: new Map<string, FrameEntry>() };
    for (const prefix of ['m:', 'p:']) {
      // Neither input alone is over budget. After clipping, code point order breaks every tie.
      local.set(prefix + 'z', { colour: 'sky', at: 900 });
      for (let i = 0; i < 249; i++) local.set(prefix + 'b' + i, { colour: 'teal', at: 100 });
      remote.items.set(prefix + 'a', { colour: '', at: 101 });
    }
    const result = mergeColours(local, remote, 100);
    expect(result.size).toBe(500);
    for (const prefix of ['m:', 'p:']) {
      expect(result.get(prefix + 'a')).toEqual({ colour: '', at: 100 });
      expect(result.has(prefix + 'z')).toBe(false);
      expect(result.get(prefix + 'b0')).toEqual({ colour: 'teal', at: 100 });
    }
  });
});

describe('this browser\'s choices as one list', () => {
  it('a choice without a time counts as 1; a time without a choice is a mark; and back again', () => {
    const e = entriesOf({ machines: { a: 'teal', b: 'sky' }, projects: { p: 'mint' } }, { v: 1, machines: { b: 50, gone: 60 }, projects: {} });
    expect(plain(e)).toEqual({ 'm:a': ['teal', 1], 'm:b': ['sky', 50], 'm:gone': ['', 60], 'p:p': ['mint', 1] });
    const s = splitEntries(e);
    expect({ ...s.choices.machines }).toEqual({ a: 'teal', b: 'sky' });
    expect({ ...s.choices.projects }).toEqual({ p: 'mint' });
    expect({ ...s.times.machines }).toEqual({ a: 1, b: 50, gone: 60 });
  });
});

describe('two devices of one person', () => {
  it('a colour chosen on one shows on the other at its next read; going back to the default reaches it too', async () => {
    const hub = fakeHub();
    const laptop = device();
    const phone = device();
    laptop.sync.attach(hub.ask);
    phone.sync.attach(hub.ask);
    await laptop.sync.settled();
    await phone.sync.settled();
    laptop.choose('m:vps', 'violet', 500);
    laptop.choose('p:agora', 'mint', 501);
    await laptop.flush();
    expect(hub.json().machines.vps).toEqual({ colour: 'violet', at: 500 });
    expect(hub.json().projects.agora).toEqual({ colour: 'mint', at: 501 });
    expect(hub.h.keys.every((k) => k === 'frame_colours')).toBe(true);
    await phone.sync.refresh();
    expect(plain(phone.held())).toEqual({ 'm:vps': ['violet', 500], 'p:agora': ['mint', 501] });

    phone.choose('m:vps', '', 600);
    await phone.flush();
    await laptop.sync.refresh();
    expect(laptop.held().get('m:vps')).toEqual({ colour: '', at: 600 });
  });

  it('two devices that both chose from the same version: the second reads again, merges and writes both', async () => {
    const hub = fakeHub();
    const a = device();
    const b = device();
    a.sync.attach(hub.ask);
    b.sync.attach(hub.ask);
    await a.sync.settled();
    await b.sync.settled();
    a.choose('m:one', 'teal', 10);
    b.choose('m:two', 'sky', 11);
    await a.flush();
    await b.flush();
    expect(Object.keys(hub.json().machines).sort()).toEqual(['one', 'two']);
    expect(b.held().get('m:one')?.colour).toBe('teal');
  });

  it('another person signed in to this browser gets their own colours, and nothing of the browser\'s goes into theirs', async () => {
    const kv = memory({ [TAG_KEY]: 'f'.repeat(32) });
    const theirs = fakeHub({ [FORMAT_KEY]: 1, machines: { x: { colour: 'sky', at: 1 } }, projects: {} });
    const d = device({ kv, held: entries({ 'm:a': ['teal', 5] }) });
    d.sync.attach(theirs.ask);
    await d.sync.settled();
    expect(plain(d.held())).toEqual({ 'm:x': ['sky', 1] });
    expect(Object.keys(theirs.json().machines)).toEqual(['x']);
  });

  it('a value from a newer window is neither read nor written over', async () => {
    const hub = fakeHub({ [FORMAT_KEY]: 2, machines: { a: { colour: 'sky', at: 1 } } });
    const d = device({ held: entries({ 'm:b': ['teal', 1] }) });
    d.sync.attach(hub.ask);
    await d.sync.settled();
    expect(d.sync.status()).toBe('newer');
    expect(hub.h.calls).toEqual(['get']);
    expect(plain(d.held())).toEqual({ 'm:b': ['teal', 1] });
  });

  it('a value this window cannot read leaves the local choice on screen and is written back as it was', async () => {
    const hub = fakeHub({ [FORMAT_KEY]: 1, machines: { a: { colour: 'rose', at: 5 } }, projects: {} });
    const d = device({ held: entries({ 'm:b': ['teal', 1] }) });
    d.sync.attach(hub.ask);
    await d.sync.settled();
    expect(plain(d.held())).toEqual({ 'm:b': ['teal', 1] });
    expect(hub.json().machines.a).toEqual({ colour: 'rose', at: 5 });
    expect(hub.json().machines.b).toEqual({ colour: 'teal', at: 1 });
  });

  it('a time from a device clock far ahead is written back cut to the hub\'s now plus five minutes', async () => {
    const hub = fakeHub();
    const d = device({ now: () => 1_000, held: entries({ 'm:a': ['teal', 10_000_000] }) });
    d.sync.attach(hub.ask);
    await d.sync.settled();
    expect(hub.json().machines.a?.at).toBe(1_000 + CLOCK_SLACK_MS);
  });

  it('an older hub, which refuses the key, leaves the colours in this browser', async () => {
    let calls = 0;
    const ask: SyncAsk = async () => { calls++; throw new CommandError('protocol.invalid_message', { field: 'key' }); };
    const d = device({ held: entries({ 'm:a': ['teal', 1] }) });
    d.sync.attach(ask);
    await d.sync.settled();
    expect(d.sync.status()).toBe('older');
    d.choose('m:b', 'sky', 2);
    await d.flush();
    expect(calls).toBe(1);
    expect(plain(d.held())).toEqual({ 'm:a': ['teal', 1], 'm:b': ['sky', 2] });
  });
});

describe('in this window', () => {
  beforeEach(() => { localStorage.clear(); resetFrameColourTimes(); setMachineColourChoices({}); setProjectColourChoices({}); themeSync.setEnabled(true); });

  it('choosing a colour keeps its time beside it, and the stores still hold the colour', () => {
    chooseMachineColour('vps', 'violet');
    chooseProjectColour('agora', 'mint');
    expect(machineColourChoices()).toEqual({ vps: 'violet' });
    expect(projectColourChoices()).toEqual({ agora: 'mint' });
    const t = frameColourTimes();
    expect(t.machines.vps).toBeGreaterThan(1);
    expect(t.projects.agora).toBeGreaterThan(1);
    expect(JSON.parse(localStorage.getItem(FRAME_COLOUR_AT_KEY) ?? '{}').v).toBe(1);
    stampFrameColour('machines', 'vps', 7);
    expect(frameColourTimes().machines.vps).toBe(7);
  });

  it('reads the times from storage each time, so another tab\'s choice is not judged by an older time', () => {
    stampFrameColour('machines', 'vps', 7);
    localStorage.setItem(FRAME_COLOUR_AT_KEY, JSON.stringify({ v: 1, machines: { vps: 99 }, projects: {} }));
    expect(frameColourTimes().machines.vps).toBe(99);
  });

  it('follows the themes switch: off, nothing is read from the hub; on, it is', async () => {
    const hub = fakeHub();
    themeSync.setEnabled(false);
    attachFrameColours(hub.ask, true);
    await frameColoursSync.settled();
    expect(frameColoursSync.status()).toBe('local');
    expect(hub.h.calls).toEqual([]);
    themeSync.setEnabled(true);
    await frameColoursSync.settled();
    expect(hub.h.calls).toContain('get');
    attachFrameColours(undefined, false);
  });
});

describe('a custom colour', () => {
  const text = (v: unknown) => JSON.stringify(v);
  const read = (v: unknown) => { const r = readColours(text(v)); if (!r.ok) throw new Error('newer'); return r.remote; };

  it('stands in a field of its own, with the nearest of the four names in its place for an older window', () => {
    const v = valueOf(entries({ 'm:a': ['#2090ff', 7], 'p:x': ['violet', 5], 'p:y': ['', 6] }));
    expect(v).toEqual({
      [FORMAT_KEY]: 1, machines: { a: { colour: 'sky', at: 7 } }, projects: { x: { colour: 'violet', at: 5 }, y: { colour: '', at: 6 } },
      custom: { machines: { a: { colour: '#2090ff', at: 7 } }, projects: { y: { colour: '', at: 6 } } },
    });
    expect(plain(read(v).items)).toEqual({ 'm:a': ['#2090ff', 7], 'p:x': ['violet', 5], 'p:y': ['', 6] });
  });

  it('is not lost to an older window, whose own later choice or removal still wins', () => {
    const mine = entries({ 'm:a': ['#2090ff', 7] });
    // What a window of 0.3.103 writes back: its map, and `custom` as it was.
    const older = (a: [string, number]) => ({ [FORMAT_KEY]: 1, machines: { a: { colour: a[0], at: a[1] } }, projects: {}, custom: { machines: { a: { colour: '#2090ff', at: 7 } } } });
    expect(plain(mergeColours(mine, read(older(['sky', 7]))))).toEqual({ 'm:a': ['#2090ff', 7] });
    expect(plain(mergeColours(new Map(), read(older(['sky', 7]))))).toEqual({ 'm:a': ['#2090ff', 7] });
    expect(plain(mergeColours(mine, read(older(['teal', 8]))))).toEqual({ 'm:a': ['teal', 8] });
    expect(plain(mergeColours(mine, read(older(['', 8]))))).toEqual({ 'm:a': ['', 8] });
  });

  it('that was taken back does not come back from a device or a field that still has it', () => {
    const back = valueOf(entries({ 'm:a': ['', 9] }));
    expect(back.custom).toEqual({ machines: { a: { colour: '', at: 9 } } });
    const stale = entries({ 'm:a': ['#2090ff', 7] });
    expect(plain(mergeColours(stale, read(back)))).toEqual({ 'm:a': ['', 9] });
    // The mark of the older map alone (its other half trimmed away or lost), and the other way round.
    expect(plain(mergeColours(stale, read({ ...back, custom: undefined })))).toEqual({ 'm:a': ['', 9] });
    expect(plain(mergeColours(stale, read({ ...back, machines: {} })))).toEqual({ 'm:a': ['', 9] });
  });

  it('is read strictly: another form is not applied, and is written back as it was', () => {
    const odd = { a: { colour: '#FFF', at: 3 }, b: { colour: 'url(x)', at: 3 }, c: { colour: 'teal', at: 3 } };
    const r = read({ [FORMAT_KEY]: 1, machines: { d: { colour: '#2090ff', at: 3 } }, projects: {}, custom: { machines: odd } });
    expect(r.items.size).toBe(0);
    expect(valueOf(r.items, r.extra)).toEqual({ [FORMAT_KEY]: 1, machines: { d: { colour: '#2090ff', at: 3 } }, projects: {}, custom: { machines: odd } });
  });
});
