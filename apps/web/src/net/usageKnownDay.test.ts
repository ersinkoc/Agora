// t-13705, point 1: a known day played into the window's own code, every number compared with what was fed in. Two machines on one
// plan account and one on another, a plan near its limit, a window that resets at midnight, a replayed usage event, and an agent that
// reported nothing. Pure: the clock is a parameter; no hub, no browser.
import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage } from '../i18n';
import { quotaView, type QuotaObs } from './quota';
import { plansOf, warningPlans } from './quotaPlans';
import { usageView } from './usageView';
import { applyEvent, emptyView, tiles, type MachineModel } from './view';

const v1 = agora.v1;
const MIN = 60_000;
// The reset instant of account A's five-hour window: midnight.
const R = Date.UTC(2026, 11, 24, 0, 0, 0);
const BEFORE = R - 10 * MIN;
const AFTER = R + 10 * MIN;

const obs = (machineId: string, window: string, usedPercent: number, resetsAtMs: number, observedAtMs: number): QuotaObs =>
  ({ machineId, tool: 'codex', window, usedPercent, resetsAtMs, observedAtMs });
// m1 and m2: one login (account A), the same reset instant 2 s apart and nearly the same percentage, read a minute apart (the newer
// reading is the higher one: within a window an account's use only grows).
// m3: another login (account B), its own reset two hours later.
const READINGS: QuotaObs[] = [
  obs('m1', 'five_hour', 82, R, R - 12 * MIN),
  obs('m1', 'seven_day', 40, R + 3 * 1440 * MIN, R - 12 * MIN),
  obs('m2', 'five_hour', 84, R + 2_000, R - 11 * MIN),
  obs('m3', 'five_hour', 30, R + 120 * MIN, R - 12 * MIN),
];
const NAMES = new Map([['m1', 'One'], ['m2', 'Two'], ['m3', 'Three']]);

// The three machines are online: an offline plan's reading may be old, so it never warns (`planOffline`).
const ONLINE = [...NAMES].map(([id, name]) => ({ id, name, os: 'linux', online: true, agentsRunning: 1, lastSeenMs: R })) as unknown as MachineModel[];
const plansAt = (now: number) => plansOf(quotaView(READINGS, [], NAMES, now), [], [], ONLINE, { words: [], now, was: new Map() });
const machinesOf = (p: { machines: readonly { id: string }[] }) => p.machines.map((m) => m.id).sort();

describe('a known day in Usage', () => {
  it('before midnight: one card for the account on two machines, one for the other account, one plan near its limit', () => {
    setLanguage('en');
    const plans = plansAt(BEFORE);
    const a = plans.find((p) => machinesOf(p).includes('m1'));
    const b = plans.find((p) => machinesOf(p).includes('m3'));
    expect(machinesOf(a!)).toEqual(['m1', 'm2']);
    expect(a!.foldedBy).toBe('readings');
    expect(machinesOf(b!)).toEqual(['m3']);
    expect(plans).toHaveLength(2);
    // A card of one account shows the freshest reading of each window.
    expect(a!.tightest).toBe(84);
    expect(b!.tightest).toBe(30);
    expect(warningPlans(plans).map(machinesOf)).toEqual([['m1', 'm2']]);
  });

  it('after midnight: the reset window shows no old percentage, the fold separates, nothing is near its limit', () => {
    const plans = plansAt(AFTER);
    const one = plans.find((p) => machinesOf(p).includes('m1'));
    const two = plans.find((p) => machinesOf(p).includes('m2'));
    const three = plans.find((p) => machinesOf(p).includes('m3'));
    // No shared fresh reading says they are one account any more: three cards.
    expect(plans).toHaveLength(3);
    expect(one!.windows.find((w) => w.window === 'five_hour')).toMatchObject({ state: 'reset' });
    expect(one!.windows.find((w) => w.window === 'five_hour')?.percent).toBeUndefined();
    expect(one!.tightest).toBe(40);
    // m2 has no fresh window: its fullest is unknown, never 0.
    expect(two!.tightest).toBeUndefined();
    expect(three!.tightest).toBe(30);
    expect(warningPlans(plans)).toEqual([]);
  });

  it('tokens: each report counted once, a replayed one not again, an agent that reported nothing is 0 with no running time made up', () => {
    const v = emptyView();
    const ev = (producer: string, seq: number, body: Record<string, unknown>) => v1.Event.create({ producerId: producer, seq, atMs: R + seq, ...body });
    let pos = 0;
    const at = (e: ReturnType<typeof ev>, p = ++pos) => applyEvent(v, p, e);
    at(ev('m1', 1, { agentStarted: { agentId: 'a1', nodeId: 'm1', worktreeId: 'w', kind: 'codex', projectId: 'p' } }));
    at(ev('m2', 1, { agentStarted: { agentId: 'a2', nodeId: 'm2', worktreeId: 'w', kind: 'codex', projectId: 'p' } }));
    at(ev('m3', 1, { agentStarted: { agentId: 'a3', nodeId: 'm3', worktreeId: 'w', kind: 'codex', projectId: 'q' } }));
    const used = (node: string, seq: number, agentId: string, inputTokens: number, outputTokens: number) =>
      ev(node, seq, { agentUsageReported: { agentId, model: 'gpt', inputTokens, outputTokens } });
    at(used('m1', 2, 'a1', 1200, 300));
    // A turn over midnight: reported in two parts, one each side.
    at(used('m1', 3, 'a1', 400, 100));
    const replayed = used('m2', 2, 'a2', 500, 100);
    at(replayed);
    // The same event again at a position the window already holds (a resend after a lost acknowledgement): not counted again.
    applyEvent(v, pos, replayed);
    const fleet = tiles(v);
    const tokens = Object.fromEntries(fleet.map((a) => [a.id.split('/').pop() ?? a.id, a.tokens]));
    expect(tokens).toMatchObject({ a1: 2000, a2: 600, a3: 0 });
    const u = usageView(fleet, R + 60 * MIN);
    expect(u.totalTokens).toBe(2600);
    expect(Object.fromEntries(u.byMachine.map((m) => [m.id, m.tokens]))).toEqual({ m1: 2000, m2: 600, m3: 0 });
    expect(u.agents).toBe(3);
  });
});
