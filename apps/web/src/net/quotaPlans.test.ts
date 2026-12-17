import { describe, expect, it } from 'vitest';
import { quotaView, type QuotaObs } from './quota';
import { plansOf, rememberFolds } from './quotaPlans';
import type { AccountWord } from './quotaTwins';
import type { GroupWord } from './quotaView';

const NOW = 1_800_000_000_000;
const MIN = 60_000;
const DAY = 24 * 60 * MIN;
const names = new Map([['bv', 'blackview'], ['gm', 'gmktec'], ['mac', 'Mac'], ['wh', 'WHITE']]);
const week = (machineId: string, percent: number, resetOffsetMs: number, days = 3): QuotaObs => (
  { machineId, tool: 'codex', window: 'seven_day', usedPercent: percent, resetsAtMs: NOW + days * DAY + resetOffsetMs, observedAtMs: NOW - MIN }
);
const same = [week('bv', 40, 0), week('gm', 41, 2000), week('mac', 40, 1000), week('wh', 42, 3000)];
const view = (obs: QuotaObs[]) => quotaView(obs, [], names, NOW);
const one = (...machines: string[]): AccountWord => ({ tool: 'codex', machines, state: 'one', at: NOW });

describe('plansOf with twin readings and the owner\'s statements (ADR-0156 Amendment A)', () => {
  it('without the clock and statements every machine keeps its own plan, as before', () => {
    expect(plansOf(view(same), [], [], []).map((p) => p.key)).toEqual(['machine:codex:bv', 'machine:codex:gm', 'machine:codex:mac', 'machine:codex:wh']);
  });

  it('four machines of one login are one plan by themselves, each reading kept', () => {
    const plans = plansOf(view(same), [], [], [], { words: [], now: NOW });
    expect(plans).toHaveLength(1);
    const p = plans[0]!;
    expect(p.key).toBe('account:codex:bv,gm,mac,wh');
    expect(p.foldedBy).toBe('readings');
    expect(p.machines.map((m) => m.name)).toEqual(['blackview', 'gmktec', 'Mac', 'WHITE']);
    expect(p.windows).toHaveLength(1);
    expect(p.folded?.map((f) => f.machine.name)).toEqual(['blackview', 'gmktec', 'Mac', 'WHITE']);
    expect(p.folded?.every((f) => f.windows.length === 1)).toBe(true);
    expect(p.differs).toBeUndefined();
  });

  it('two logins stay two plans', () => {
    const two = view([week('bv', 64, 0, 3), week('gm', 40, 0, 1)]);
    expect(plansOf(two, [], [], [], { words: [], now: NOW }).map((p) => p.key)).toEqual(['machine:codex:bv', 'machine:codex:gm']);
  });

  it('the owner\'s statement keeps two logins one card and says when they differ', () => {
    const two = view([week('bv', 64, 0, 3), week('gm', 40, 0, 1)]);
    const plans = plansOf(two, [], [], [], { words: [one('bv', 'gm')], now: NOW });
    expect(plans).toHaveLength(1);
    expect(plans[0]).toMatchObject({ foldedBy: 'owner', differs: true });
  });

  it('a stale reading ends the fold for that machine only', () => {
    const v = view([week('bv', 40, 0), week('gm', 41, 1000), { ...week('mac', 40, 500), observedAtMs: NOW - 8 * DAY }]);
    expect(plansOf(v, [], [], [], { words: [], now: NOW }).map((p) => p.key)).toEqual(['account:codex:bv,gm', 'machine:codex:mac']);
  });

  it('a signed quota group wins', () => {
    const groups: GroupWord[] = [{ machine: 'wh', kind: 'codex', account: '', group: 'team-max' }];
    const plans = plansOf(view(same), groups, [], [], { words: [one('bv', 'gm', 'mac', 'wh')], now: NOW });
    expect(plans.map((p) => p.key).sort()).toEqual(['account:codex:bv,gm,mac', 'group:codex:team-max']);
  });

  it('machines the owner told apart are two cards, each naming the other and holding the machines to take the word back', () => {
    const word: AccountWord = { tool: 'codex', machines: ['bv', 'gm'], state: 'apart', at: NOW };
    const plans = plansOf(view([week('bv', 40, 0), week('gm', 41, 1000)]), [], [], [], { words: [word], now: NOW });
    expect(plans.map((p) => p.key)).toEqual(['machine:codex:bv', 'machine:codex:gm']);
    expect(plans[0]?.apart).toEqual({ machines: ['bv', 'gm'], names: ['gmktec'] });
    expect(plans[1]?.apart).toEqual({ machines: ['gm', 'bv'], names: ['blackview'] });
    expect(plansOf(view([week('bv', 40, 0), week('gm', 41, 1000)]), [], [], [], { words: [], now: NOW })[0]?.apart).toBeUndefined();
  });

  it('a machine that shared a card by its readings earlier in this visit and no longer matches says so', () => {
    const together = plansOf(view(same), [], [], [], { words: [], now: NOW });
    const was = rememberFolds(new Map(), together);
    expect(was.get('codex:bv')).toEqual(['bv', 'gm', 'mac', 'wh']);
    // WHITE's reading drifts away; the three others still fold, WHITE stands alone and names them.
    const now = plansOf(view([week('bv', 40, 0), week('gm', 41, 2000), week('mac', 40, 1000), week('wh', 90, 3000)]), [], [], [], { words: [], now: NOW, was });
    const alone = now.find((p) => p.key === 'machine:codex:wh');
    expect(alone?.split).toEqual({ names: ['blackview', 'gmktec', 'Mac'] });
    expect(now.find((p) => p.folded)?.split).toBeUndefined();
    // Without the memory (a fresh visit) there is nothing to say.
    expect(plansOf(view([week('bv', 40, 0), week('wh', 90, 3000)]), [], [], [], { words: [], now: NOW })[0]?.split).toBeUndefined();
  });
});
