import { describe, expect, it } from 'vitest';
import { quotaView, type QuotaObs } from './quota';
import { foldsOf, isEvidence, pairVerdict, pairWord, type AccountWord } from './quotaTwins';
import type { GroupWord } from './quotaView';

const NOW = 1_800_000_000_000;
const MIN = 60_000;
const DAY = 24 * 60 * MIN;
const names = new Map<string, string>();

/** One machine's reading of a seven-day window: anchored (resets in `days`), observed `agoMin` minutes ago. */
const week = (machineId: string, percent: number, resetOffsetMs: number, agoMin = 1, days = 3, tool = 'codex'): QuotaObs => (
  { machineId, tool, window: 'seven_day', usedPercent: percent, resetsAtMs: NOW + days * DAY + resetOffsetMs, observedAtMs: NOW - agoMin * MIN }
);
const five = (machineId: string, percent: number, resetsInMin: number, agoMin = 1, tool = 'claude-code'): QuotaObs => (
  { machineId, tool, window: 'five_hour', usedPercent: percent, resetsAtMs: NOW + resetsInMin * MIN, observedAtMs: NOW - agoMin * MIN }
);
const view = (obs: QuotaObs[]) => quotaView(obs, [], names, NOW);
const one = (tool: string, ...machines: string[]): AccountWord => ({ tool, machines: [...machines].sort(), state: 'one', at: NOW });
const apart = (tool: string, ...machines: string[]): AccountWord => ({ tool, machines: [...machines].sort(), state: 'apart', at: NOW });
const at = (w: AccountWord, when: number): AccountWord => ({ ...w, at: when });

const sameLogin = [week('bv', 40, 0), week('gm', 41, 2000), week('mac', 40, 1000), week('wh', 42, 3000)];

describe('folds by twin readings (ADR-0156 Amendment A)', () => {
  const ids = (folds: ReturnType<typeof foldsOf>) => folds.map((f) => ({ t: f.tool, m: f.machines, c: f.confirmed, s: f.source, d: f.differs }));

  it('four machines of one login fold by themselves, with no click', () => {
    expect(ids(foldsOf(view(sameLogin), [], [], NOW))).toEqual([{ t: 'codex', m: ['bv', 'gm', 'mac', 'wh'], c: [], s: 'readings', d: false }]);
  });

  it('two logins never fold: their reset instants differ by days', () => {
    expect(foldsOf(view([five('bv', 64, 4 * 60, 1), five('gm', 40, 2 * 60, 1)]), [], [], NOW)).toEqual([]);
    expect(foldsOf(view([week('bv', 64, 0, 1, 3, 'claude-code'), week('gm', 40, 0, 1, 1, 'claude-code')]), [], [], NOW)).toEqual([]);
  });

  it('an idle window is no evidence: it rolls with every reading and would match any other idle login', () => {
    const idle = [
      { machineId: 'bv', tool: 'antigravity', window: 'five_hour', usedPercent: 0, resetsAtMs: NOW - MIN + 300 * MIN, observedAtMs: NOW - MIN },
      { machineId: 'gm', tool: 'antigravity', window: 'five_hour', usedPercent: 0, resetsAtMs: NOW - MIN + 300 * MIN, observedAtMs: NOW - MIN },
    ];
    expect(foldsOf(view(idle), [], [], NOW)).toEqual([]);
    const bar = view(idle).tools[0]!.machines[0]!.bars[0]!;
    expect(isEvidence(bar, NOW)).toBe(false);
    expect(isEvidence({ ...bar, percent: 3 }, NOW)).toBe(false);
    expect(isEvidence({ ...bar, percent: 3, resetsAtMs: NOW + 120 * MIN }, NOW)).toBe(true);
  });

  it('unknown stays separate: a one-sided window, a stale reading and a reset reading give no evidence', () => {
    const oneSided = view([week('bv', 40, 0), five('gm', 40, 120, 1, 'codex')]);
    expect(pairVerdict(oneSided.tools[0]!.machines[0]!.bars, oneSided.tools[0]!.machines[1]!.bars, NOW)).toBe('none');
    expect(foldsOf(oneSided, [], [], NOW)).toEqual([]);
    expect(foldsOf(view([week('bv', 40, 0), { ...week('gm', 40, 1000), observedAtMs: NOW - 8 * DAY }]), [], [], NOW)).toEqual([]);
    expect(foldsOf(view([week('bv', 40, 0), { ...week('gm', 40, 1000), resetsAtMs: NOW - 1 }]), [], [], NOW)).toEqual([]);
  });

  it('every pair of a set must agree, never a chain of pairs', () => {
    const chain = view([week('a', 40, 0), week('b', 40, 4000), week('c', 40, 8000)]);
    expect(ids(foldsOf(chain, [], [], NOW))).toEqual([{ t: 'codex', m: ['a', 'b'], c: [], s: 'readings', d: false }]);
  });

  it('percentages that disagree while observed together do not fold; samples far apart in time prove nothing', () => {
    expect(foldsOf(view([week('a', 40, 0), week('b', 52, 1000)]), [], [], NOW)).toEqual([]);
    // Samples 89 minutes apart: equal reset instants alone establish nothing.
    expect(foldsOf(view([week('a', 40, 0, 1), week('b', 52, 1000, 90)]), [], [], NOW)).toEqual([]);
    expect(foldsOf(view([week('a', 40, 0, 1), week('b', 40, 1000, 90)]), [], [], NOW)).toEqual([]);
    // A reset instant that differs is a contradiction whatever the sample times.
    expect(pairVerdict(view([week('a', 40, 0, 1), week('b', 40, 9000, 90)]).tools[0]!.machines[0]!.bars, view([week('a', 40, 0, 1), week('b', 40, 9000, 90)]).tools[0]!.machines[1]!.bars, NOW)).toBe('differ');
  });

  it('the owner\'s "one account" keeps the fold whatever the readings say, with a note when a pair differs', () => {
    const two = view([week('bv', 64, 0, 3), week('gm', 40, 0, 1)]);
    expect(ids(foldsOf(two, [], [one('codex', 'bv', 'gm')], NOW))).toEqual([{ t: 'codex', m: ['bv', 'gm'], c: ['bv', 'gm'], s: 'owner', d: true }]);
    const none = view([week('bv', 40, 0), { ...week('gm', 40, 0), usedPercent: 0 }]);
    expect(ids(foldsOf(none, [], [one('codex', 'bv', 'gm')], NOW))).toEqual([{ t: 'codex', m: ['bv', 'gm'], c: ['bv', 'gm'], s: 'owner', d: false }]);
  });

  it('the owner\'s "not the same account" stops that pair folding by readings', () => {
    expect(foldsOf(view(sameLogin), [], [apart('codex', 'bv', 'gm')], NOW).map((f) => f.machines)).toEqual([['bv', 'mac', 'wh']]);
    expect(foldsOf(view([week('a', 40, 0), week('b', 40, 1000)]), [], [apart('codex', 'a', 'b')], NOW)).toEqual([]);
  });

  it('a machine joins an owner fold by readings only if it is a twin of every machine in it', () => {
    const v = view([week('a', 40, 0), week('b', 41, 1000), week('c', 40, 500), week('d', 40, 3 * DAY)]);
    expect(ids(foldsOf(v, [], [one('codex', 'a', 'b')], NOW))).toEqual([{ t: 'codex', m: ['a', 'b', 'c'], c: ['a', 'b'], s: 'owner', d: false }]);
  });

  it('a machine in a signed quota group is the owner\'s own word and is never folded again', () => {
    const groups: GroupWord[] = [{ machine: 'wh', kind: 'codex', account: '', group: 'team-max' }];
    expect(foldsOf(view(sameLogin), groups, [], NOW)[0]?.machines).toEqual(['bv', 'gm', 'mac']);
    expect(foldsOf(view(sameLogin), groups, [one('codex', 'bv', 'gm', 'mac', 'wh')], NOW)[0]?.machines).toEqual(['bv', 'gm', 'mac']);
  });
  it('a joiner by readings does not make the card owner-confirmed: confirmed members are reported separately', () => {
    const v = view([week('a', 40, 0), week('b', 41, 1000), week('c', 40, 500)]);
    const [f] = foldsOf(v, [], [one('codex', 'a', 'b')], NOW);
    expect(f?.machines).toEqual(['a', 'b', 'c']);
    expect(f?.confirmed).toEqual(['a', 'b']);
    // Without the joiner's evidence the card is the confirmed pair alone.
    const [g] = foldsOf(view([week('a', 40, 0), week('b', 41, 1000), { ...week('c', 40, 500), observedAtMs: NOW - 7 * 60 * MIN }]), [], [one('codex', 'a', 'b')], NOW);
    expect(g?.machines).toEqual(['a', 'b']);
    expect(foldsOf(v, [], [], NOW)[0]?.confirmed).toEqual([]);
  });

  it('overlapping and crossing statements end the same on every device: the latest wins, apart wins a tie, a narrower word keeps the other pairs', () => {
    const v = view([week('a', 40, 0), week('b', 41, 1000), week('c', 40, 500)]);
    const wide = at(one('codex', 'a', 'b', 'c'), 10);
    const narrow = at(apart('codex', 'a', 'b'), 20);
    expect(pairWord([wide, narrow], 'codex', 'a', 'b')).toBe('apart');
    expect(pairWord([wide, narrow], 'codex', 'a', 'c')).toBe('one');
    expect(pairWord([wide, at(apart('codex', 'a', 'b'), 10)], 'codex', 'a', 'b')).toBe('apart');
    expect(pairWord([at(one('codex', 'a', 'b'), 30), narrow], 'codex', 'a', 'b')).toBe('one');
    const perms = [[wide, narrow], [narrow, wide]].map((w) => foldsOf(v, [], w, NOW).map((f) => [f.machines, f.confirmed]));
    expect(perms[0]).toEqual(perms[1]);
    // a and c stay confirmed together; b, told apart from a, does not join the card by readings either.
    expect(perms[0]).toEqual([[['a', 'c'], ['a', 'c']]]);
  });

  it('two overlapping "one" words give the same cards in any order', () => {
    const v = view([week('a', 40, 0), week('b', 41, 1000), week('c', 40, 500), week('d', 40, 9 * DAY)]);
    const w1 = at(one('codex', 'a', 'b'), 5);
    const w2 = at(one('codex', 'b', 'c', 'd'), 7);
    const run = (ws: AccountWord[]) => foldsOf(v, [], ws, NOW).map((f) => [f.machines, f.confirmed]);
    expect(run([w1, w2])).toEqual(run([w2, w1]));
    expect(run([w1, w2])[0]).toEqual([['b', 'c', 'd'], ['b', 'c', 'd']]);
  });

  it('a short window that agrees does not outvote a long window that contradicts', () => {
    const both = (machineId: string, longPercent: number, longReset: number): QuotaObs[] => [
      five(machineId, 30, 120, 1, 'codex'),
      { machineId, tool: 'codex', window: 'seven_day', usedPercent: longPercent, resetsAtMs: NOW + 3 * DAY + longReset, observedAtMs: NOW - MIN },
    ];
    expect(foldsOf(view([...both('a', 40, 0), ...both('b', 40, 60_000)]), [], [], NOW)).toEqual([]);
    expect(foldsOf(view([...both('a', 40, 0), ...both('b', 40, 1000)]), [], [], NOW)).toHaveLength(1);
  });

  it('a sample older than six hours is no evidence, even on a weekly window that still counts as fresh', () => {
    const old = (m: string, off: number) => ({ ...week(m, 40, off), observedAtMs: NOW - 7 * 60 * MIN });
    expect(foldsOf(view([old('a', 0), old('b', 1000)]), [], [], NOW)).toEqual([]);
    expect(foldsOf(view([{ ...week('a', 40, 0), observedAtMs: NOW - 5 * 60 * MIN }, { ...week('b', 40, 1000), observedAtMs: NOW - 5 * 60 * MIN }]), [], [], NOW)).toHaveLength(1);
  });
});

describe('owner decisions and machines joining by readings', () => {
  it('resolves equal-time overlapping confirmations by key in either input order', () => {
    const v = view([week('c', 90, 0), week('b', 60, 0), week('a', 30, 0)]);
    const ab = one('codex', 'a', 'b');
    const bc = one('codex', 'b', 'c');
    for (const words of [[ab, bc], [bc, ab]]) {
      expect(foldsOf(v, [], words, NOW)).toEqual([
        { tool: 'codex', machines: ['a', 'b'], confirmed: ['a', 'b'], source: 'owner', differs: true },
      ]);
    }
  });

  it('keeps apart on a tie in both orders, but lets a newer confirmation win for this tool only', () => {
    const yes = one('codex', 'a', 'b');
    const no = apart('codex', 'a', 'b');
    for (const words of [[yes, no], [no, yes]]) {
      expect(pairWord(words, 'codex', 'a', 'b')).toBe('apart');
      expect(pairWord(words, 'other', 'a', 'b')).toBeUndefined();
      expect(pairWord([...words, at(yes, NOW + 1)], 'codex', 'a', 'b')).toBe('one');
    }
  });

  it('checks a joiner against every confirmed member and every earlier joiner', () => {
    const words = [one('codex', 'c', 'd')];
    const v = view([week('d', 45, 0), week('b', 50, 0), week('c', 45, 0), week('a', 40, 0)]);
    // a and b each agree with c and d, but not with each other. Only a joins.
    expect(foldsOf(v, [], words, NOW)).toEqual([
      { tool: 'codex', machines: ['a', 'c', 'd'], confirmed: ['c', 'd'], source: 'owner', differs: false },
    ]);
    // An apart decision with just d is enough to exclude a, leaving room for b.
    expect(foldsOf(v, [], [...words, apart('codex', 'a', 'd')], NOW)).toEqual([
      { tool: 'codex', machines: ['b', 'c', 'd'], confirmed: ['c', 'd'], source: 'owner', differs: false },
    ]);
  });

  it('reports a conflict between the last two confirmed machines even if the first agrees with both', () => {
    const v = view([week('a', 45, 0), week('b', 40, 0), week('c', 50, 0)]);
    expect(foldsOf(v, [], [one('codex', 'a', 'b', 'c')], NOW)).toEqual([
      { tool: 'codex', machines: ['a', 'b', 'c'], confirmed: ['a', 'b', 'c'], source: 'owner', differs: true },
    ]);
  });
});
