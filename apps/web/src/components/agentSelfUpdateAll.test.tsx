// @vitest-environment jsdom
// t-5518 (1): "Update all agents". The dialog shows every machine's plans first (agents that run the same program as one row, refusals in
// their own words, running agents left out unless ticked), then one press runs them, and each row says how its run ended.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { actionBytes, type SelfUpdateAction, type SelfUpdateFinished, type SelfUpdatePlan } from '../net/agentSelfUpdate';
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
});

describe('Settings → Agents', () => {
  it('offers "Update all agents" when more than one machine can update its agents, and asks every one of them', async () => {
    const { AgentsSettings } = await import('./AgentsSettings');
    const { demoSettingsKinds } = await import('../fixtures');
    localStorage.clear();
    const asked = new Set<string>();
    const actions: FleetActions = {
      plan: async (node, kind, _c, allow) => { asked.add(node); return planFor(node, kind, allow); },
      start: async (node, p) => `su-${node}-${p.action.kind}`,
    };
    const machine = (id: string, capabilities: string[]) => ({ id, name: id, os: 'linux', online: true, agentsRunning: 0, lastSeenMs: Date.now(), capabilities });
    const draw = (machines: ReturnType<typeof machine>[]) => act(() => root.render(<AgentsSettings machines={machines} loadKinds={async () => demoSettingsKinds}
      selfUpdates={{ actions, log: undefined, finished: [] }} />));
    // One machine: its own list's "Update all" is enough.
    draw([machine('laptop', ['agent.self_update.v1']), machine('old', [])]);
    await until(() => !!document.querySelector('[data-update-all-agents]') || text().includes('Update agents on this machine'));
    expect(document.querySelector('[data-update-all-agents]')).toBeNull();
    draw([machine('laptop', ['agent.self_update.v1']), machine('vps', ['agent.self_update.v1'])]);
    await until(() => !!document.querySelector('[data-update-all-agents]'));
    expect(text()).toContain('2 machines can update their agents from here');
    await act(async () => { button(/^Update all agents$/)!.click(); });
    expect(text()).toContain('Update all agents on 2 machines?');
    await until(() => button(/^Update \d+ agents?$/)?.disabled === false);
    expect([...asked].sort()).toEqual(['laptop', 'vps']);
  });
});
