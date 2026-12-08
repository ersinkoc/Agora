import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { applyEvent, emptyView, tiles, type View } from './view';

const ev = (producer: string, seq: number, body: Record<string, unknown>, atMs = seq * 10) =>
  agora.v1.Event.create({ producerId: producer, seq, atMs, ...body });
const options = (agentId: string, mode: string) => ({ agentSessionOptions: { agentId, modes: [{ id: mode, name: mode }], currentMode: mode } });
const started = (agentId: string, nodeId = 'n1') => ({ agentStarted: { agentId, nodeId, kind: 'acp' } });
const modeOf = (v: View, key: string) => v.agents.get(key)?.session?.currentMode;

// Follow-ups ("A report about an agent before its start", t-4229): a machine may record an agent's first modes, config, commands,
// session and state before its start. The window holds them for that start, as the hub's view does, and shows them on the agent.
describe('reports before an agent\'s start', () => {
  it('are held for the start and shown on the agent, the last of each kind', () => {
    const v = emptyView();
    let pos = 0;
    const apply = (e: ReturnType<typeof ev>) => applyEvent(v, ++pos, e);
    apply(ev('n1', 1, options('a', 'ask')));
    apply(ev('n1', 2, options('a', 'plan')));
    apply(ev('n1', 3, { agentCommands: { agentId: 'a', commands: [{ name: '/plan' }] } }));
    apply(ev('n1', 4, { agentSessionConfig: { agentId: 'a', options: [{ id: 'effort', name: 'Effort' }] } }));
    apply(ev('n1', 5, { agentStateChanged: { agentId: 'a', state: 2, reported: true } }));
    apply(ev('n2', 1, options('a', 'other')));
    expect(v.agents.size).toBe(0);
    apply(ev('n1', 6, started('a')));
    const a = v.agents.get('n1/a');
    expect(modeOf(v, 'n1/a')).toBe('plan');
    expect(a?.session?.commands?.map((c) => c.name)).toEqual(['/plan']);
    expect(a?.session?.config?.map((c) => c.id)).toEqual(['effort']);
    expect([a?.state, a?.reported, a?.sinceMs]).toEqual([2, true, 50]);
    expect([...(v.early ?? new Map()).keys()]).toEqual(['n2/a']);
    expect(tiles(v)[0]?.session?.currentMode).toBe('plan');
    apply(ev('n1', 7, options('a', 'code')));
    expect(modeOf(v, 'n1/a')).toBe('code');
    // The hub's own report and a blank id are never held.
    apply(ev('hub', 1, options('b', 'x')));
    apply(ev('n1', 8, options('', 'x')));
    expect(v.early?.size).toBe(1);
    apply(ev('hub', 2, { nodeForgotten: { nodeId: 'n2' } }));
    expect(v.early?.size).toBe(0);
  });

  it('are bounded per machine and aged by its own clock', () => {
    const v = emptyView();
    let pos = 0;
    applyEvent(v, ++pos, ev('n2', 1, options('kept', 'plan')));
    for (let i = 0; i <= 64; i++) applyEvent(v, ++pos, ev('n1', i + 1, options(`a${i}`, 'plan')));
    expect(v.early?.size).toBe(65); // n1's 64 and n2's one
    expect(v.early?.has('n1/a0')).toBe(false);
    expect(v.early?.has('n1/a64') && v.early?.has('n2/kept')).toBe(true);
    // Bytes: five agents' commands near the hub's bound are over a machine's budget.
    const w = emptyView();
    const big = (agentId: string) => ({ agentCommands: { agentId, commands: [{ name: '/x', description: 'd'.repeat(60 * 1024) }] } });
    ['b0', 'b1', 'b2', 'b3', 'b4'].forEach((id, i) => applyEvent(w, i + 1, ev('n1', i + 1, big(id))));
    expect([...(w.early ?? new Map()).keys()]).toEqual(['n1/b1', 'n1/b2', 'n1/b3', 'n1/b4']);
    // Time: held past 60 s by the machine's clock, dropped at the start; a later report of that machine drops it too.
    const t = emptyView();
    applyEvent(t, 1, ev('n1', 1, options('late', 'plan'), 1_000));
    applyEvent(t, 2, ev('n1', 2, started('late'), 61_001));
    expect(modeOf(t, 'n1/late')).toBeUndefined();
    applyEvent(t, 3, ev('n1', 3, options('old', 'plan'), 100_000));
    applyEvent(t, 4, ev('n2', 1, options('x', 'plan'), 160_001));
    expect(t.early?.has('n1/old')).toBe(true);
    applyEvent(t, 5, ev('n1', 4, options('new', 'plan'), 160_001));
    expect([t.early?.has('n1/old'), t.early?.has('n1/new')]).toEqual([false, true]);
    applyEvent(t, 6, ev('n1', 5, started('new'), 160_000));
    expect(modeOf(t, 'n1/new')).toBe('plan');
  });
});
