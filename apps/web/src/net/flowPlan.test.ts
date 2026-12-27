import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { holdsGive, planWait } from './flowPlan';
import type { QuotaObs } from './quota';

const NOW = 1_800_000_000_000;
const HOUR = 3_600_000;
interface Row { window: string; percent: number; read: number; resets: number | null; holds: boolean }
const table = JSON.parse(readFileSync(new URL('../../../../crates/agora-mesh/tests/fixtures/plan-spent.json', import.meta.url), 'utf8')) as { rows: Row[] };

const agent = (id: string, machineId: string, more: { kind?: string; account?: string; closed?: boolean } = {}) => ({ id: `${machineId}/${id}`, name: id, kind: 'claude-code', machineId, ...more });
const read = (machineId: string, window: string, usedPercent: number, resetsAtMs: number, tool = 'claude-code'): QuotaObs => ({ machineId, tool, window, usedPercent, resetsAtMs, observedAtMs: NOW - 60_000 });

describe('the plan limit a flow waits for (t-15884)', () => {
  it('holds by the table the writer is held to', () => {
    expect(table.rows.length).toBeGreaterThan(5);
    for (const row of table.rows) {
      const obs = { ...read('m', row.window, row.percent, row.resets === null ? 0 : NOW + row.resets), observedAtMs: NOW + row.read };
      expect(holdsGive(obs, NOW), JSON.stringify(row)).toBe(row.holds);
    }
  });

  it('names the last reset of an agent, and of the agents the earliest', () => {
    const a = agent('a', 'one'), b = agent('b', 'two');
    const obs = [read('one', 'five_hour', 97, NOW + HOUR), read('one', 'seven_day', 99, NOW + 50 * HOUR), read('two', 'five_hour', 95, NOW + 3 * HOUR), read('two', 'seven_day', 60, NOW + 90 * HOUR)];
    expect(planWait([a], [a, b], obs, NOW)).toEqual({ window: 'seven_day', resetsAtMs: NOW + 50 * HOUR });
    expect(planWait([a, b], [a, b], obs, NOW)).toEqual({ window: 'five_hour', resetsAtMs: NOW + 3 * HOUR });
    // Once that one has reset, `b` is free: nothing to wait for.
    expect(planWait([a, b], [a, b], obs, NOW + 3 * HOUR)).toBeUndefined();
  });

  it('says nothing unless every agent of the part is held and the reading is its own', () => {
    const a = agent('a', 'one'), b = agent('b', 'two');
    const full = [read('one', 'five_hour', 100, NOW + HOUR)];
    expect(planWait([], [a], full, NOW)).toBeUndefined();
    expect(planWait([a, b], [a, b], full, NOW)).toBeUndefined();
    expect(planWait([a], [a, agent('c', 'one', { account: 'acct-1' })], full, NOW)).toBeUndefined();
    // Another tool's account, or one of a closed agent, does not count.
    for (const other of [agent('c', 'one', { account: 'acct-1', kind: 'codex' }), agent('c', 'one', { account: 'acct-1', closed: true })]) {
      expect(planWait([a], [a, other], full, NOW)?.window).toBe('five_hour');
    }
    expect(planWait([a], [a], [read('one', 'five_hour', 100, NOW + HOUR, 'codex')], NOW)).toBeUndefined();
  });
});
