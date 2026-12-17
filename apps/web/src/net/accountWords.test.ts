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
});
