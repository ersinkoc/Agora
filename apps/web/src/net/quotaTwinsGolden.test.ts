// The cases of the twin-readings rule shared with the terminal client (crates/agora-tui/tests/golden/quota-twins.json, read by
// crates/agora-tui/src/usage.rs too): the same readings must fold the same machines in both, so the two cannot drift (ADR-0156 Amendment A).
import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { quotaView, type QuotaObs } from './quota';
import { foldsOf } from './quotaTwins';

interface Reading { machine: string; tool: string; window: string; used_percent: number; resets_at_ms: number; observed_at_ms: number }
interface Case { name: string; now: number; readings: Reading[]; folds: { tool: string; machines: string[] }[] }

const golden = JSON.parse(readFileSync('../../crates/agora-tui/tests/golden/quota-twins.json', 'utf8')) as { cases: Case[] };
const order = (a: { tool: string; machines: readonly string[] }, b: { tool: string; machines: readonly string[] }) => a.tool.localeCompare(b.tool) || (a.machines[0] ?? '').localeCompare(b.machines[0] ?? '');

it('has cases to share', () => { expect(golden.cases.length).toBeGreaterThan(10); });

for (const c of golden.cases) {
  it(`folds as the shared golden case says: ${c.name}`, () => {
    const obs: QuotaObs[] = c.readings.map((r) => ({ machineId: r.machine, tool: r.tool, window: r.window, usedPercent: r.used_percent, resetsAtMs: r.resets_at_ms, observedAtMs: r.observed_at_ms }));
    const names = new Map(c.readings.map((r) => [r.machine, r.machine]));
    const got = foldsOf(quotaView(obs, [], names, c.now), [], [], c.now).map((f) => ({ tool: f.tool, machines: [...f.machines] })).sort(order);
    expect(got).toEqual([...c.folds].sort(order));
  });
}
