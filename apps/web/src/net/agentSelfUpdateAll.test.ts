// t-5518 (1): "Update all agents". A machine is asked and run one agent at a time; machines go at once; each plan is the window's own
// and is asked again just before it runs; one machine failing never stops another.
import { describe, expect, it } from 'vitest';
import { actionBytes, type SelfUpdateAction, type SelfUpdateFinished, type SelfUpdatePlan } from './agentSelfUpdate';
import { collectPlans, runMachine, runnable, type FleetActions, type FleetRow, type RowState } from './agentSelfUpdateAll';

async function planFor(node: string, kind: string, allow: boolean, over: Partial<SelfUpdateAction> = {}, running: string[] = []): Promise<SelfUpdatePlan> {
  const program = kind.split('-')[0]!;
  const action: SelfUpdateAction = {
    nodeId: node, kind, check: false, executable: `/home/you/.local/bin/${program}`, argv: [program, 'update'], fromVersion: '1.0.0',
    allowWhileRunning: allow, ...over,
  };
  return { action, running, hash: new Uint8Array(await crypto.subtle.digest('SHA-256', actionBytes(action) as BufferSource)) };
}

const tick = () => new Promise((r) => setTimeout(r, 0));

/** Actions whose plans and starts are counted; a machine must never have two at once. */
function counted(plan: (node: string, kind: string, allow: boolean) => Promise<SelfUpdatePlan>) {
  const inFlight = new Map<string, number>();
  const calls: string[] = [];
  let overlap = false;
  const enter = (node: string) => { const n = (inFlight.get(node) ?? 0) + 1; inFlight.set(node, n); if (n > 1) overlap = true; };
  const leave = (node: string) => inFlight.set(node, (inFlight.get(node) ?? 1) - 1);
  const actions: FleetActions = {
    plan: async (node, kind, _check, allow) => { enter(node); calls.push(`plan ${node} ${kind}`); await tick(); leave(node); return plan(node, kind, allow); },
    start: async (node, p) => { calls.push(`start ${node} ${p.action.kind}`); await tick(); return `su-${node}-${p.action.kind}`; },
  };
  return { actions, calls, overlap: () => overlap };
}

const finishedOf = (node: string, kind: string, code = ''): SelfUpdateFinished =>
  ({ node, updateId: `su-${node}-${kind}`, kind, check: false, from: '1.0.0', to: code ? '' : '2.0.0', code, detail: '', exitCode: 0 });

describe('collecting the plans', () => {
  it('asks a machine one agent at a time and merges agents whose plans run the same program', async () => {
    const c = counted((node, kind, allow) => planFor(node, kind, allow, kind === 'wrongstack-chat' ? { executable: '/home/you/.local/bin/wrongstack' } : {}));
    const kinds = [{ kind: 'claude-code', name: 'Claude Code' }, { kind: 'wrongstack', name: 'WrongStack' }, { kind: 'wrongstack-chat', name: 'WrongStack chat' }];
    const rows = await collectPlans({ id: 'laptop', name: 'laptop', kinds }, c.actions, false, () => true);
    expect(c.overlap()).toBe(false);
    expect(c.calls).toEqual(['plan laptop claude-code', 'plan laptop wrongstack', 'plan laptop wrongstack-chat']);
    expect(rows.map((r) => r.kinds.map((k) => k.kind))).toEqual([['claude-code'], ['wrongstack', 'wrongstack-chat']]);
  });

  it('keeps a refusal in its own words and never takes a plan whose hash is not its own', async () => {
    const actions: FleetActions = {
      plan: async (node, kind, _c, allow) => {
        if (kind === 'claude-code') throw { code: 'agent.update.no_updater', params: { kind, detail: 'npm_scripts', package: '@anthropic-ai/claude-code', allowed: 'canvas' } };
        const p = await planFor(node, kind, allow);
        if (kind === 'codex') p.action.argv = ['codex', 'update', '--other'];
        return p;
      },
      start: async () => 'x',
    };
    const rows = await collectPlans({ id: 'laptop', name: 'laptop', kinds: [{ kind: 'claude-code', name: 'Claude Code' }, { kind: 'codex', name: 'Codex' }] }, actions, false, () => true);
    expect(rows.map((r) => r.refusal)).toEqual([
      { key: 'self-update-err-npm-scripts', pkg: '@anthropic-ai/claude-code', allowed: 'canvas' },
      { key: 'self-update-err-plan', pkg: '' },
    ]);
    expect(rows.every((r) => !r.plan)).toBe(true);
  });

  it('leaves agents that are running out unless running ones are allowed', async () => {
    const p = await planFor('laptop', 'codex', false, {}, ['agent-4']);
    const row: FleetRow = { key: 'laptop\ncodex', node: 'laptop', kinds: [{ kind: 'codex', name: 'Codex' }], plan: p, running: p.running };
    expect(runnable(row, false)).toBe(false);
    expect(runnable(row, true)).toBe(true);
    expect(runnable({ ...row, plan: undefined }, true)).toBe(false);
  });

  it('leaves a merged row out when any of its kinds has agents running, not only the first', async () => {
    // WrongStack and WrongStack chat run one program; only the chat kind has an agent running.
    const actions: FleetActions = {
      plan: async (node, kind, _c, allow) => planFor(node, kind, allow, { executable: '/home/you/.local/bin/wrongstack', argv: ['wrongstack', 'update'] },
        kind === 'wrongstack-chat' && !allow ? ['agent-7'] : []),
      start: async () => 'x',
    };
    const machine = { id: 'laptop', name: 'laptop', kinds: [{ kind: 'wrongstack', name: 'WrongStack' }, { kind: 'wrongstack-chat', name: 'WrongStack chat' }] };
    const rows = await collectPlans(machine, actions, false, () => true);
    expect(rows).toHaveLength(1);
    expect(rows[0]!.running).toEqual(['agent-7']);
    expect(runnable(rows[0]!, false)).toBe(false);
  });
});

describe('running them', () => {
  const rowsFor = async (node: string, kinds: string[]) => Promise.all(kinds.map(async (kind) =>
    ({ key: `${node}\n${kind}`, node, kinds: [{ kind, name: kind }], plan: await planFor(node, kind, false), running: [] } as FleetRow)));

  it('starts the next agent only once the machine says how the last one ended', async () => {
    const c = counted((node, kind, allow) => planFor(node, kind, allow));
    const rows = await rowsFor('laptop', ['claude-code', 'codex']);
    const states = new Map<string, RowState>();
    let release: ((f: SelfUpdateFinished) => void) | undefined;
    const waitFor = (node: string, id: string) => new Promise<SelfUpdateFinished | undefined>((r) => { release = (f) => r(f); void node; void id; });
    const done = runMachine('laptop', rows, c.actions, false, waitFor, (k, s) => states.set(k, s), () => false);
    for (let i = 0; i < 20 && !release; i++) await tick();
    expect(c.calls).toEqual(['plan laptop claude-code', 'start laptop claude-code']);
    expect(states.get('laptop\nclaude-code')).toEqual({ state: 'running', updateId: 'su-laptop-claude-code' });
    const first = release!;
    release = undefined;
    first(finishedOf('laptop', 'claude-code'));
    for (let i = 0; i < 20 && !release; i++) await tick();
    expect(c.calls).toEqual(['plan laptop claude-code', 'start laptop claude-code', 'plan laptop codex', 'start laptop codex']);
    release!(finishedOf('laptop', 'codex', 'agent.update.failed'));
    await done;
    expect(states.get('laptop\nclaude-code')).toMatchObject({ state: 'done', finished: { to: '2.0.0' } });
    expect(states.get('laptop\ncodex')).toMatchObject({ state: 'done', finished: { code: 'agent.update.failed' } });
    expect(c.overlap()).toBe(false);
  });

  it('runs nothing that changed since it was shown, or whose agents started meanwhile, and goes on with the next', async () => {
    const rows = await rowsFor('laptop', ['claude-code', 'codex', 'wrongstack']);
    const started: string[] = [];
    const actions: FleetActions = {
      plan: async (node, kind, _c, allow) => {
        if (kind === 'claude-code') return planFor(node, kind, allow, { executable: '/opt/other/claude' });
        if (kind === 'codex') return planFor(node, kind, allow, {}, ['agent-9']);
        return planFor(node, kind, allow);
      },
      start: async (node, p) => { started.push(p.action.kind); return `su-${node}-${p.action.kind}`; },
    };
    const states = new Map<string, RowState>();
    await runMachine('laptop', rows, actions, false, async (n, id) => finishedOf(n, id.split('-').slice(2).join('-')), (k, s) => states.set(k, s), () => false);
    expect(started).toEqual(['wrongstack']);
    expect(states.get('laptop\nclaude-code')).toEqual({ state: 'failed', refusal: { key: 'self-update-all-changed', pkg: '' } });
    expect(states.get('laptop\ncodex')).toEqual({ state: 'skipped', running: 1 });
    expect(states.get('laptop\nwrongstack')).toMatchObject({ state: 'done' });
  });

  it('stops a machine whose run never gets an answer, and a refused start or a stop ends nothing else', async () => {
    const rows = await rowsFor('laptop', ['claude-code', 'codex']);
    const plan: FleetActions['plan'] = (node, kind, _c, allow) => planFor(node, kind, allow);
    const states = new Map<string, RowState>();
    await runMachine('laptop', rows, { plan, start: async (n, p) => `su-${n}-${p.action.kind}` }, false, async () => undefined, (k, s) => states.set(k, s), () => false);
    expect(states.get('laptop\nclaude-code')).toEqual({ state: 'failed', refusal: { key: 'self-update-all-no-answer', pkg: '' } });
    expect(states.get('laptop\ncodex')).toEqual({ state: 'stopped' });
    // A refused start: that row says why, the next still runs.
    states.clear();
    const start: FleetActions['start'] = async (n, p) => { if (p.action.kind === 'claude-code') throw { code: 'agent.update.in_progress' }; return `su-${n}-${p.action.kind}`; };
    await runMachine('laptop', rows, { plan, start }, false, async (n) => finishedOf(n, 'codex'), (k, s) => states.set(k, s), () => false);
    expect(states.get('laptop\nclaude-code')).toEqual({ state: 'failed', refusal: { key: 'self-update-err-in-progress', pkg: '', allowed: undefined } });
    expect(states.get('laptop\ncodex')).toMatchObject({ state: 'done' });
    // Stopped: nothing more starts.
    states.clear();
    let stop = false;
    await runMachine('laptop', rows, { plan, start: async (n, p) => { stop = true; return `su-${n}-${p.action.kind}`; } }, false, async (n) => finishedOf(n, 'claude-code'), (k, s) => states.set(k, s), () => stop);
    expect(states.get('laptop\ncodex')).toEqual({ state: 'stopped' });
  });

  it('plans every kind of a merged row again, and skips it when any of them has agents running now', async () => {
    const same = { executable: '/home/you/.local/bin/wrongstack', argv: ['wrongstack', 'update'] };
    const row: FleetRow = { key: 'laptop\nwrongstack', node: 'laptop', kinds: [{ kind: 'wrongstack', name: 'WrongStack' }, { kind: 'wrongstack-chat', name: 'WrongStack chat' }],
      plan: await planFor('laptop', 'wrongstack', false, same), running: [] };
    const asked: string[] = [];
    const started: string[] = [];
    let chatRunning = true;
    const actions: FleetActions = {
      plan: async (node, kind, _c, allow) => { asked.push(kind); return planFor(node, kind, allow, same, kind === 'wrongstack-chat' && chatRunning && !allow ? ['agent-7'] : []); },
      start: async (n, p) => { started.push(p.action.kind); return `su-${n}-${p.action.kind}`; },
    };
    const states = new Map<string, RowState>();
    await runMachine('laptop', [row], actions, false, async (n) => finishedOf(n, 'wrongstack'), (k, s) => states.set(k, s), () => false);
    expect(asked).toEqual(['wrongstack', 'wrongstack-chat']);
    expect(started).toEqual([]);
    expect(states.get('laptop\nwrongstack')).toEqual({ state: 'skipped', running: 1 });
    // Allowed: it runs once, the first kind's plan.
    asked.length = 0;
    await runMachine('laptop', [row], actions, true, async (n) => finishedOf(n, 'wrongstack'), (k, s) => states.set(k, s), () => false);
    expect(started).toEqual(['wrongstack']);
    expect(states.get('laptop\nwrongstack')).toMatchObject({ state: 'done' });
    // A kind whose plan drifted fails the whole row.
    chatRunning = false;
    started.length = 0;
    const drift: FleetActions = { ...actions, plan: async (node, kind, c, allow) => kind === 'wrongstack-chat' ? planFor(node, kind, allow, { executable: '/opt/other' }) : actions.plan(node, kind, c, allow) };
    await runMachine('laptop', [row], drift, false, async (n) => finishedOf(n, 'wrongstack'), (k, s) => states.set(k, s), () => false);
    expect(started).toEqual([]);
    expect(states.get('laptop\nwrongstack')).toEqual({ state: 'failed', refusal: { key: 'self-update-all-changed', pkg: '' } });
  });

  it('one machine failing never stops another', async () => {
    const a = await rowsFor('laptop', ['claude-code']);
    const b = await rowsFor('vps', ['claude-code']);
    const actions: FleetActions = {
      plan: async (node, kind, _c, allow) => { if (node === 'laptop') throw new Error('gone'); return planFor(node, kind, allow); },
      start: async (n, p) => `su-${n}-${p.action.kind}`,
    };
    const states = new Map<string, RowState>();
    await Promise.allSettled([
      runMachine('laptop', a, actions, false, async () => undefined, (k, s) => states.set(k, s), () => false),
      runMachine('vps', b, actions, false, async (n) => finishedOf(n, 'claude-code'), (k, s) => states.set(k, s), () => false),
    ]);
    expect(states.get('laptop\nclaude-code')).toMatchObject({ state: 'failed', refusal: { key: 'self-update-err-other' } });
    expect(states.get('vps\nclaude-code')).toMatchObject({ state: 'done', finished: { to: '2.0.0' } });
  });
});
