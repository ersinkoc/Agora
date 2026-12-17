import { beforeEach, describe, expect, it } from 'vitest';
import { accountsValue, mergeAccounts, readAccounts, resetAccounts, withWord, withoutApart, wordsOf, type AccountEntry } from './accountWords';
import { ACCOUNTS } from './accountsSync';
import { wordKey } from './quotaTwins';

const e = (tool: string, machines: string[], state: AccountEntry['state'], at: number): AccountEntry => ({ tool, machines, state, at });
const map = (...es: AccountEntry[]) => new Map(es.map((x) => [wordKey(x), x]));

describe('the owner\'s account words (usage_accounts)', () => {
  beforeEach(() => resetAccounts());

  it('the value round-trips and is the same bytes whatever the order', () => {
    const a = map(e('codex', ['b', 'a'].sort(), 'one', 5), e('claude-code', ['x', 'y'], 'apart', 7));
    const b = map(e('claude-code', ['x', 'y'], 'apart', 7), e('codex', ['a', 'b'], 'one', 5));
    expect(JSON.stringify(accountsValue(a))).toBe(JSON.stringify(accountsValue(b)));
    const r = readAccounts(JSON.stringify(accountsValue(a)));
    const byKey = (m: ReadonlyMap<string, AccountEntry>) => [...m.entries()].sort((x, y) => (x[0] < y[0] ? -1 : 1));
    expect(r.ok && byKey(r.remote.words)).toEqual(byKey(a));
  });

  it('anything not shaped like a word, an unknown format or a newer one is handled without throwing', () => {
    expect(readAccounts('')).toEqual({ ok: true, remote: { words: new Map() } });
    expect(readAccounts('{nope')).toEqual({ ok: true, remote: { words: new Map() } });
    expect(readAccounts('{"agora-accounts":2,"words":{}}')).toEqual({ ok: false, newer: true });
    const bad = JSON.stringify({ 'agora-accounts': 1, words: { a: { tool: 'codex', machines: ['only'], state: 'one', at: 1 }, b: { tool: 'codex', machines: ['a', 'b'], state: 'maybe', at: 1 }, c: 5, d: { tool: 'codex', machines: ['a', 'b'], state: 'one', at: 3 } } });
    const r = readAccounts(bad);
    expect(r.ok && [...r.remote.words.values()]).toEqual([e('codex', ['a', 'b'], 'one', 3)]);
  });

  it('unknown fields of a newer writer in the same format are written back', () => {
    const r = readAccounts(JSON.stringify({ 'agora-accounts': 1, words: {}, future: { x: 1 } }));
    expect(r.ok && r.remote.extra).toEqual({ future: { x: 1 } });
    expect(r.ok && accountsValue(new Map(), r.remote.extra)).toMatchObject({ future: { x: 1 } });
  });

  it('a later word wins by key, the hub\'s on a tie', () => {
    const local = map(e('codex', ['a', 'b'], 'one', 5));
    expect([...mergeAccounts(local, { words: map(e('codex', ['a', 'b'], 'none', 9)) }).values()][0]?.state).toBe('none');
    expect([...mergeAccounts(local, { words: map(e('codex', ['a', 'b'], 'none', 2)) }).values()][0]?.state).toBe('one');
    expect([...mergeAccounts(local, { words: map(e('codex', ['a', 'b'], 'apart', 5)) }).values()][0]?.state).toBe('apart');
    expect(ACCOUNTS.same(local, map(e('codex', ['a', 'b'], 'one', 5)))).toBe(true);
  });

  it('"not the same account" takes back an overlapping "one account", and the marks do not count', () => {
    const one = map(e('codex', ['a', 'b', 'c'], 'one', 1));
    const next = withWord(one, 'codex', ['a', 'b'], 'apart', 9);
    expect(wordsOf(next).map((w) => [w.machines, w.state])).toEqual([[['a', 'b'], 'apart']]);
    const back = withWord(next, 'codex', ['a', 'b', 'c'], 'one', 11);
    expect(wordsOf(back).map((w) => [w.machines, w.state])).toEqual([[['a', 'b', 'c'], 'one']]);
    expect(wordsOf(withWord(back, 'codex', ['a', 'b', 'c'], 'none', 12))).toEqual([]);
  });

  it('a word about one machine, or about too many, is ignored; another tool\'s words are left alone', () => {
    expect(withWord(new Map(), 'codex', ['a'], 'one', 1).size).toBe(0);
    expect(withWord(new Map(), 'codex', Array.from({ length: 33 }, (_, i) => `m${i}`), 'one', 1).size).toBe(0);
    const other = map(e('claude-code', ['a', 'b'], 'one', 1));
    expect(wordsOf(withWord(other, 'codex', ['a', 'b'], 'apart', 2)).map((w) => w.tool).sort()).toEqual(['claude-code', 'codex']);
  });

  it('taking back a machine\'s "not the same account" leaves every other word, such as a confirmation of two others', () => {
    const words = map(e('codex', ['a', 'b'], 'apart', 1), e('codex', ['a', 'c'], 'apart', 2), e('codex', ['b', 'c'], 'one', 3), e('codex', ['b', 'd'], 'apart', 4));
    const next = withoutApart(words, 'codex', 'a', 9);
    expect(wordsOf(next).map((w) => [w.machines, w.state])).toEqual([[['b', 'c'], 'one'], [['b', 'd'], 'apart']]);
    expect(wordsOf(withoutApart(words, 'claude-code', 'a', 9))).toHaveLength(4);
  });

  it('counts unique machines before the 32-machine limit on both read and write', () => {
    const ids = Array.from({ length: 32 }, (_, i) => String(i).padStart(2, '0'));
    const repeated = [...ids].reverse().concat('01');
    const expected = map(e('codex', ids, 'one', 5));
    expect(withWord(new Map(), 'codex', repeated, 'one', 5)).toEqual(expected);
    const r = readAccounts(JSON.stringify({ 'agora-accounts': 1, words: {
      valid: e('codex', repeated, 'one', 5),
      oversized: e('codex', [...ids, '32'], 'one', 6),
      single: e('codex', ['a', 'a'], 'apart', 7),
    } }));
    expect(r.ok && r.remote.words).toEqual(expected);
  });

  it('keeps the newest 200 entries including withdrawals, breaking ties by key on read, merge and edit', () => {
    const pair = (id: string, at: number) => e('codex', [id, 'zz'], 'one', at);
    const recent = Array.from({ length: 198 }, (_, i) => pair(String(i), i + 3));
    const a = pair('a', 2);
    const older = map(pair('z', 2), pair('old', 1), a);
    const mark = e('codex', ['x', 'y'], 'none', 201);
    const expected = map(...recent, a, mark);
    const all = map(...older.values(), ...recent, mark);
    const r = readAccounts(JSON.stringify(accountsValue(all)));
    expect(r.ok && r.remote.words).toEqual(expected);
    expect(mergeAccounts(older, { words: map(...recent, mark) })).toEqual(expected);
    expect(withWord(map(pair('z', 2), a, ...recent), 'codex', ['x', 'y'], 'none', 201)).toEqual(expected);
  });

  it('withdraws only opposite decisions sharing at least two machines and keeps earlier withdrawals dated', () => {
    const opposite = e('codex', ['a', 'b'], 'one', 1);
    const single = e('codex', ['a', 'd'], 'one', 2);
    const same = e('codex', ['a', 'c'], 'apart', 3);
    const withdrawn = e('codex', ['b', 'c'], 'none', 4);
    const before = map(opposite, single, same, withdrawn);
    const next = withWord(before, 'codex', ['a', 'b', 'c'], 'apart', 9);
    const expected = map(e('codex', ['a', 'b'], 'none', 9), single, same, withdrawn, e('codex', ['a', 'b', 'c'], 'apart', 9));
    expect(next).toEqual(expected);
    expect(mergeAccounts(next, { words: before })).toEqual(expected);
  });

  it('keeps dated withdrawals for every affected pair so stale devices cannot restore them', () => {
    const stale = map(e('codex', ['a', 'b'], 'apart', 5), e('codex', ['a', 'c'], 'apart', 6));
    const next = withoutApart(stale, 'codex', 'a', 9);
    const expected = map(e('codex', ['a', 'b'], 'none', 9), e('codex', ['a', 'c'], 'none', 9));
    expect(next).toEqual(expected);
    expect(mergeAccounts(next, { words: stale })).toEqual(expected);
  });

  it('clips both clocks before resolving a tie in favour of the hub withdrawal', () => {
    const local = map(e('codex', ['a', 'b'], 'one', 500));
    const remote = map(e('codex', ['a', 'b'], 'none', 400));
    expect(mergeAccounts(local, { words: remote }, 100)).toEqual(map(e('codex', ['a', 'b'], 'none', 100)));
  });
});
