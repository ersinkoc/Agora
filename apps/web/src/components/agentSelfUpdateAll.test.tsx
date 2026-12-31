// @vitest-environment jsdom
// t-5518 (1): "Update all agents". The dialog shows every machine's plans first (agents that run the same program as one row, refusals in
// their own words, running agents left out unless ticked), then one press runs them, and each row says how its run ended.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { actionBytes, programHash, type SelfUpdateAction, type SelfUpdateFinished, type SelfUpdatePlan } from '../net/agentSelfUpdate';
import type { FleetActions, FleetMachine } from '../net/agentSelfUpdateAll';
import { SelfUpdateAllDialog } from './AgentSelfUpdateAll';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

async function planFor(node: string, kind: string, allow: boolean, running: string[] = []): Promise<SelfUpdatePlan> {
  const program = kind.startsWith('wrongstack') ? 'wstack' : kind.split('-')[0]!;
  const action: SelfUpdateAction = {
    nodeId: node, kind, check: false, executable: `/home/you/.local/bin/${program}`, argv: [program, 'update'], fromVersion: '1.0.0', allowWhileRunning: allow,
  };
  return { action, running, hash: new Uint8Array(await crypto.subtle.digest('SHA-256', actionBytes(action) as BufferSource)) };
}

const MACHINES: FleetMachine[] = [
  { id: 'laptop', name: 'laptop', kinds: [{ kind: 'claude-code', name: 'Claude Code' }, { kind: 'wrongstack', name: 'WrongStack' }, { kind: 'wrongstack-chat', name: 'WrongStack chat' }] },
  { id: 'vps', name: 'vps', kinds: [{ kind: 'codex', name: 'Codex' }, { kind: 'claude-code', name: 'Claude Code' }] },
];

let host: HTMLDivElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; });
const text = () => document.body.textContent?.replace(/[⁨⁩]/g, '') ?? '';
const until = async (ok: () => boolean) => { for (let i = 0; i < 200 && !ok(); i++) await act(async () => { await new Promise((r) => setTimeout(r, 5)); }); };
const button = (name: RegExp) => [...document.querySelectorAll('button')].find((b) => name.test(b.textContent ?? '')) as HTMLButtonElement | undefined;
const row = (key: string) => document.querySelector(`[data-row="${key}"]`);

describe('updating all agents', () => {
  it('keeps check results local to a machine, kind and installed version', async () => {
    const machines = ['one', 'two', 'three', 'four'].map(id => ({
      id, name: id, kinds: [{ kind: 'cli', name: 'CLI', check: id !== 'three' }],
    }));
    const checks = ['one', 'four'].map(node => ({
      node, kind: 'cli', updateId: 'same', check: true, from: '1.0.0',
      to: node === 'one' ? '1.0.0' : '0.9.0', code: '', detail: '', exitCode: 0,
    }));
    const actions = { plan: (node: string, kind: string) => planFor(node, kind, false), start: vi.fn() };
    act(() => root.render(<SelfUpdateAllDialog machines={machines} actions={actions} finished={checks} onClose={() => {}} />));
    await until(() => !!row('four/cli'));
    expect(row('one/cli')?.textContent).toContain('Check completed');
    expect(row('two/cli')?.textContent).toContain('Not checked');
    expect(row('three/cli')?.textContent).toContain('Cannot check for updates');
    expect(row('four/cli')?.textContent).toContain('Not checked');
    expect(actions.start).not.toHaveBeenCalled();
  });

  it('only signs the matching newer plans when the owner filters the batch', async () => {
    const machines = ['one', 'two', 'three', 'four', 'five'].map(id => ({
      id, name: id, kinds: [{ kind: 'cli', name: 'CLI', check: true }],
    }));
    const hash = await programHash('/home/you/.local/bin/cli');
    const checks = machines.map(({ id: node }) => ({
      programHash: hash,
      node, kind: 'cli', updateId: 'old', check: true, from: '1.0.0', to: '1.0.0',
      latest: node === 'two' ? '1.0.0' : node === 'four' ? '0.9.9' : node === 'five' ? '2.0.0-rc' : '1.0.10',
      code: node === 'three' ? 'agent.update.failed' : '', detail: '', exitCode: 0,
    }));
    const start = vi.fn(async () => 'new');
    const actions = { plan: (node: string, kind: string) => planFor(node, kind, false), start };
    act(() => root.render(<SelfUpdateAllDialog machines={machines} actions={actions} finished={checks} answerWaitMs={10} onClose={() => {}} />));
    await until(() => !!row('five/cli'));
    expect(row('one/cli')?.textContent?.replace(/[⁨⁩]/g, '')).toContain('Version 1.0.10 available');
    expect(row('two/cli')?.textContent).toContain('Up to date');
    expect(row('three/cli')?.textContent).toContain('Not checked');
    expect(row('four/cli')?.textContent).toContain('Check completed');
    expect(row('five/cli')?.textContent).toContain('Check completed');
    await act(() => document.querySelector<HTMLInputElement>('input[type=checkbox]')!.click());
    expect(start).not.toHaveBeenCalled();
    await act(() => button(/^Update 1 agent$/)!.click());
    await until(() => start.mock.calls.length > 0);
    expect(start).toHaveBeenCalledTimes(1);
    expect(start).toHaveBeenCalledWith('one', expect.anything());
  });

  it('refuses a confirmed-only update when the selected version changes before signing', async () => {
    const machines = [{ id: 'one', name: 'one', kinds: [{ kind: 'cli', name: 'CLI', check: true }] }];
    const checks = [{ node: 'one', kind: 'cli', updateId: 'old', check: true, from: '1.0.0', to: '1.0.0',
      programHash: await programHash('/home/you/.local/bin/cli'), latest: '2.0.0', code: '', detail: '', exitCode: 0 }];
    let version = '1.0.0';
    const actions = { plan: async () => {
      const p = await planFor('one', 'cli', false);
      const action = { ...p.action, fromVersion: version };
      return { ...p, action, hash: new Uint8Array(await crypto.subtle.digest('SHA-256', actionBytes(action) as BufferSource)) };
    }, start: vi.fn() };
    act(() => root.render(<SelfUpdateAllDialog machines={machines} actions={actions} finished={checks} onClose={() => {}} />));
    await until(() => !!row('one/cli'));
    await act(() => document.querySelector<HTMLInputElement>('input[type=checkbox]')!.click());
    version = '2.0.0';
    await act(() => button(/^Update 1 agent$/)!.click());
    await until(() => text().includes('Something changed'));
    expect(text()).toContain('Something changed');
    expect(actions.start).not.toHaveBeenCalled();
  });

  it('does not use a check for an alias or a different executable at the same version', async () => {
    const machines = [{ id: 'one', name: 'one', kinds: [
      { kind: 'wrongstack', name: 'W', check: true }, { kind: 'wrongstack-chat', name: 'W Chat', check: true },
    ] }];
    const check = { node: 'one', kind: 'wrongstack', updateId: 'old', check: true, from: '1.0.0', to: '1.0.0',
      programHash: await programHash('/opt/wstack'), latest: '2.0.0', code: '', detail: '', exitCode: 0 };
    const checks = [check, { ...check, kind: 'wrongstack-chat', updateId: 'new', programHash: await programHash('/home/you/.local/bin/wstack') }];
    const actions = { plan: (node: string, kind: string) => planFor(node, kind, false), start: vi.fn() };
    act(() => root.render(<SelfUpdateAllDialog machines={machines} actions={actions} finished={checks} onClose={() => {}} />));
    await until(() => !!row('one/wrongstack'));
    expect(row('one/wrongstack')?.textContent).toContain('Not checked');
    expect(text()).not.toContain('available');
    expect(document.querySelector('input[type=checkbox]')).toBeNull();
  });

  it('shows every plan first, then runs them, and says per row how each ended', async () => {
    const started: string[] = [];
    const actions: FleetActions = {
      plan: async (node, kind, _c, allow) => {
        if (node === 'laptop' && kind === 'claude-code') throw { code: 'agent.update.no_updater', params: { kind, detail: 'npm_scripts', package: '@anthropic-ai/claude-code', allowed: '' } };
        return planFor(node, kind, allow, node === 'vps' && kind === 'codex' && !allow ? ['agent-4'] : []);
      },
      start: async (node, p) => { started.push(`${node}/${p.action.kind}`); return `su-${node}-${p.action.kind}`; },
    };
    let finished: SelfUpdateFinished[] = [];
    const onClose = vi.fn();
    const draw = () => root.render(<SelfUpdateAllDialog machines={MACHINES} actions={actions} finished={finished} onClose={onClose} />);
    act(draw);
    expect(text()).toContain('Update all agents on 2 machines?');
    await until(() => !!button(/^Update \d+ agents?$/) && !button(/^Update \d+ agents?$/)!.disabled);
    // Refused in its own words, with npm's commands; WrongStack's two kinds are one row; Codex runs agents and is left out.
    // npm's refusal is one line; its commands are behind "How to fix", closed.
    expect(row('laptop/claude-code')?.textContent).toContain('Needs one npm setting first.');
    expect(row('laptop/claude-code')?.textContent).not.toContain('Claude Code needs');
    expect(row('laptop/claude-code')?.querySelector<HTMLDetailsElement>('details[data-how-to-fix]')?.open).toBe(false);
    expect(row('laptop/claude-code')?.querySelector('details')?.textContent).toContain('npm config set allow-scripts=@anthropic-ai/claude-code --location=user');
    expect(row('laptop/wrongstack')?.textContent).toContain('WrongStack · WrongStack chat');
    expect(row('laptop/wrongstack-chat')).toBeNull();
    expect(row('vps/codex')?.textContent).toContain('Left out: one of these agents is running.');
    expect(button(/^Update \d+ agents?$/)!.textContent).toBe('Update 2 agents');
    expect(started).toEqual([]);
    await act(async () => { button(/^Update 2 agents$/)!.click(); });
    await until(() => started.length === 2);
    expect(started.sort()).toEqual(['laptop/wrongstack', 'vps/claude-code']);
    expect(row('vps/claude-code')?.getAttribute('data-state')).toBe('running');
    expect(row('vps/claude-code')?.textContent).toContain('Updating from 1.0.0…');
    finished = [
      { node: 'laptop', updateId: 'su-laptop-wrongstack', kind: 'wrongstack', check: false, from: '1.0.0', to: '2.0.0', code: '', detail: '', exitCode: 0 },
      { node: 'vps', updateId: 'su-vps-claude-code', kind: 'claude-code', check: false, from: '1.0.0', to: '', code: 'agent.update.probe_failed', detail: 'no_longer_starts', exitCode: 0 },
    ];
    act(draw);
    await until(() => !!button(/^Close$/));
    expect(row('laptop/wrongstack')?.textContent).toContain('Updated WrongStack · WrongStack chat from 1.0.0 to 2.0.0.');
    expect(row('vps/claude-code')?.textContent).toContain('Claude Code no longer starts after its update.');
    expect(row('vps/codex')?.textContent).toContain('Left out');
    await act(async () => { button(/^Close$/)!.click(); });
    expect(onClose).toHaveBeenCalled();
  });

  it('asks the plans again when running agents are allowed, and runs them too', async () => {
    const asked: boolean[] = [];
    const actions: FleetActions = {
      plan: async (node, kind, _c, allow) => { asked.push(allow); return planFor(node, kind, allow, allow ? [] : ['agent-4']); },
      start: async (node, p) => `su-${node}-${p.action.kind}`,
    };
    act(() => root.render(<SelfUpdateAllDialog machines={[MACHINES[1]!]} actions={actions} finished={[]} onClose={() => {}} />));
    expect(text()).toContain('Update all agents on vps?');
    await until(() => text().includes('Nothing here can be updated now.'));
    const box = document.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    await act(async () => { box.click(); });
    await until(() => button(/^Update 2 agents$/)?.disabled === false);
    expect(asked).toEqual([false, false, true, true]);
  });

  it('starts nothing more once closed, and says when a machine never answers', async () => {
    const started: string[] = [];
    const actions: FleetActions = {
      plan: async (node, kind, _c, allow) => planFor(node, kind, allow),
      start: async (node, p) => { started.push(p.action.kind); return `su-${node}-${p.action.kind}`; },
    };
    act(() => root.render(<SelfUpdateAllDialog machines={[MACHINES[1]!]} actions={actions} finished={[]} onClose={() => {}} answerWaitMs={30} />));
    await until(() => button(/^Update 2 agents$/)?.disabled === false);
    await act(async () => { button(/^Update 2 agents$/)!.click(); });
    await until(() => text().includes('The machine did not say how this ended'));
    expect(started).toEqual(['codex']);
    expect(row('vps/claude-code')?.textContent).toContain('Not started.');
    // Closed mid-run: the queue ends where it is.
    started.length = 0;
    act(() => root.render(<SelfUpdateAllDialog key="again" machines={[MACHINES[1]!]} actions={actions} finished={[]} onClose={() => {}} />));
    await until(() => button(/^Update 2 agents$/)?.disabled === false);
    await act(async () => { button(/^Update 2 agents$/)!.click(); });
    await until(() => started.length === 1);
    act(() => root.render(<></>));
    await act(async () => { await new Promise((r) => setTimeout(r, 30)); });
    expect(started).toEqual(['codex']);
  });

  it('ignores rapid double-click on Update before re-render (F516924)', async () => {
    const plan = vi.fn((node: string, kind: string, _c: boolean, allow: boolean) => planFor(node, kind, allow));
    const start = vi.fn(() => new Promise<string>(() => {}));
    act(() => root.render(<SelfUpdateAllDialog machines={[MACHINES[1]!]} actions={{ plan, start }} finished={[]} onClose={() => {}} />));
    await until(() => button(/^Update 2 agents$/)?.disabled === false);
    plan.mockClear();
    const goBtn = button(/^Update 2 agents$/)!;
    act(() => {
      goBtn.click();
      goBtn.click();
    });
    // The start comes behind the plan's answer, on a busy machine later than any fixed wait; a second one would come right behind it.
    await until(() => start.mock.calls.length > 0);
    await act(async () => { await new Promise((r) => setTimeout(r, 20)); });
    expect(plan).toHaveBeenCalledTimes(1);
    expect(start).toHaveBeenCalledTimes(1);
  });

  it('ignores rapid double-click on UpdateAllAgentsButton (F516936)', async () => {
    const loadKinds = vi.fn(() => new Promise<never>(() => {}));
    const { UpdateAllAgentsButton } = await import('./MachineAgentUpdates');
    const machine = (id: string) => ({ id, name: id, os: 'linux' as const, online: true, agentsRunning: 0, lastSeenMs: 0, capabilities: ['agent.self_update.v1'] });
    act(() => root.render(<UpdateAllAgentsButton machines={[machine('m1'), machine('m2')]}
      updates={{ loadKinds, selfUpdates: { actions: { plan: vi.fn(), start: vi.fn() }, finished: [] } } as never} />));
    const btn = document.querySelector('[data-update-all-agents]') as HTMLButtonElement;
    act(() => {
      btn.click();
      btn.click();
    });
    expect(loadKinds).toHaveBeenCalledTimes(2);
  });

  it('resets asking state when able machines drop below 2 and recover (F517020)', async () => {
    const loadKinds = vi.fn(() => new Promise<never>(() => {}));
    const { UpdateAllAgentsButton } = await import('./MachineAgentUpdates');
    const machine = (id: string) => ({ id, name: id, os: 'linux' as const, online: true, agentsRunning: 0, lastSeenMs: 0, capabilities: ['agent.self_update.v1'] });
    const updates = { loadKinds, selfUpdates: { actions: { plan: vi.fn(), start: vi.fn() }, finished: [] } } as never;
    act(() => root.render(<UpdateAllAgentsButton machines={[machine('m1'), machine('m2')]} updates={updates} />));
    const btn = () => document.querySelector('[data-update-all-agents]') as HTMLButtonElement;
    act(() => { btn().click(); });
    expect(btn().disabled).toBe(true);

    act(() => root.render(<UpdateAllAgentsButton machines={[machine('m1')]} updates={updates} />));
    act(() => root.render(<UpdateAllAgentsButton machines={[machine('m1'), machine('m2')]} updates={updates} />));
    expect(btn().disabled).toBe(false);
  });
});
