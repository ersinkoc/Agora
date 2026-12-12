// @vitest-environment jsdom
// t-5518 step 2 (ADR-0166 item 6): an agent's own updater runs from its machine's page (#/machines/<id>), and "Update all agents" sits
// on the Machines page's head; Settings → Agents only links there. A machine is asked what it has when its view opens or the button is pressed, never before.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { demoSettingsKinds } from '../fixtures';
import { actionBytes, type SelfUpdateAction, type SelfUpdatePlan } from '../net/agentSelfUpdate';
import type { MachineModel } from '../net/view';
import { AgentsSettings } from './AgentsSettings';
import { MachineAgentUpdates, UpdateAllAgentsButton, updateKinds, type AgentUpdates, type MachineKind } from './MachineAgentUpdates';
import { NetworkView } from './NetworkView';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; });
const text = () => document.body.textContent?.replace(/[⁨⁩]/g, '') ?? '';
const until = async (ok: () => boolean) => { for (let i = 0; i < 200 && !ok(); i++) await act(async () => { await new Promise((r) => setTimeout(r, 5)); }); };
const button = (name: RegExp) => [...document.querySelectorAll('button')].find((b) => name.test(b.textContent ?? '')) as HTMLButtonElement | undefined;

const SELF = 'agent.self_update.v1';
const machine = (id: string, capabilities: string[] = [SELF], online = true): MachineModel =>
  ({ id, name: id, os: 'linux', online, agentsRunning: 0, lastSeenMs: Date.now(), capabilities }) as MachineModel;

async function planFor(node: string, kind: string, allow: boolean): Promise<SelfUpdatePlan> {
  const action: SelfUpdateAction = { nodeId: node, kind, check: false, executable: `/usr/bin/${kind}`, argv: [kind, 'update'], fromVersion: '1.0.0', allowWhileRunning: allow };
  return { action, running: [], hash: new Uint8Array(await crypto.subtle.digest('SHA-256', actionBytes(action) as BufferSource)) };
}

/** What each machine was asked for its agents, and for which plans. */
function fake(kinds: (node: string) => Promise<readonly MachineKind[]> = async () => demoSettingsKinds) {
  const asked: string[] = [];
  const planned: string[] = [];
  const updates: AgentUpdates = {
    loadKinds: async (node) => { asked.push(node); return kinds(node); },
    selfUpdates: {
      actions: { plan: async (node, kind, _c, allow) => { planned.push(`${node}:${kind}`); return planFor(node, kind, allow); }, start: async (node, p) => `su-${node}-${p.action.kind}` },
      log: undefined, finished: [],
    },
  };
  return { updates, asked, planned };
}

describe('the agents a machine updates', () => {
  it('are its installed agents, not the plain terminal or the public list\'s untested ones, one per kind and by name', () => {
    // A machine that does not say which kinds update themselves (the demo's kinds without that word).
    const older = demoSettingsKinds.map(({ selfUpdate: _s, updateCheck: _c, ...k }) => k);
    expect(updateKinds([...older, { kind: 'shell', name: 'Terminal', installed: true }, { kind: 'codex', name: 'Codex', installed: true }]).map((k) => k.kind))
      .toEqual(['antigravity-acp', 'claude-code', 'codex', 'fake-adapter', 'wrongstack']);
  });

  // t-6441: a terminal kind and its chat kind run one program, and one update replaces it under both.
  it('are one row for the kinds that run one program, updated through its terminal kind, whichever comes first', () => {
    const list: MachineKind[] = [
      { kind: 'wrongstack-acp', name: 'WrongStack', installed: true, level: 3, program: 'wstack' },
      { kind: 'antigravity-acp', name: 'Antigravity', installed: true, level: 3, program: 'agy' },
      { kind: 'wrongstack', name: 'WrongStack', installed: true, level: 2, program: 'wstack' },
      { kind: 'antigravity', name: 'Antigravity', installed: true, level: 2, program: 'agy' },
      // A chat kind alone keeps its row; one that is not installed is not counted.
      { kind: 'opencode-acp', name: 'opencode', installed: true, level: 3, program: 'opencode' },
      { kind: 'codex', name: 'Codex', installed: false, level: 2, program: 'agy' },
    ];
    expect(updateKinds(list)).toEqual([
      { kind: 'antigravity', name: 'Antigravity' }, { kind: 'opencode-acp', name: 'opencode' }, { kind: 'wrongstack', name: 'WrongStack' },
    ]);
    // Two names for one program are both said; a machine that names no program keeps a row per kind.
    expect(updateKinds([{ kind: 'a', name: 'Alpha', installed: true, level: 2, program: 'x' }, { kind: 'b', name: 'Beta', installed: true, level: 3, program: 'x' }]))
      .toEqual([{ kind: 'a', name: 'Alpha · Beta' }]);
    expect(updateKinds([{ kind: 'wrongstack', name: 'WrongStack', installed: true }, { kind: 'wrongstack-acp', name: 'WrongStack', installed: true }]).map((k) => k.kind))
      .toEqual(['wrongstack', 'wrongstack-acp']);
  });

  // ADR-0166 Amendment A: a machine that says which kinds it would update decides the rows, their updater and where Check shows.
  it('are, once the machine says, only the programs one of whose kinds updates itself, through that kind, with Check only where it checks', () => {
    const list: MachineKind[] = [
      { kind: 'claude-acp', name: 'Claude Agent', installed: true, level: 3, program: 'claude' },
      { kind: 'claude-code', name: 'Claude Code', installed: true, level: 2, program: 'claude', selfUpdate: true },
      { kind: 'wrongstack', name: 'WrongStack', installed: true, level: 2, program: 'wstack', selfUpdate: true, updateCheck: true },
      // A terminal kind with no `[update]`: no row, whatever its level says.
      { kind: 'aider', name: 'Aider', installed: true, level: 2, program: 'aider' },
      // An adapter kind that updates itself is its program's updater even beside a terminal kind that does not.
      { kind: 'odd', name: 'Odd', installed: true, level: 2, program: 'odd' },
      { kind: 'odd-acp', name: 'Odd chat', installed: true, level: 3, program: 'odd', selfUpdate: true, updateCheck: true },
    ];
    expect(updateKinds(list)).toEqual([
      { kind: 'claude-code', name: 'Claude Agent · Claude Code', check: false },
      { kind: 'odd-acp', name: 'Odd · Odd chat', check: true },
      { kind: 'wrongstack', name: 'WrongStack', check: true },
    ]);
    // A machine that says it of none (an older one) keeps the level rule, with no word on Check.
    expect(updateKinds(list.map(({ selfUpdate: _s, updateCheck: _c, ...k }) => k)).map((k) => [k.kind, k.check])).toEqual([
      ['aider', undefined], ['claude-code', undefined], ['odd', undefined], ['wrongstack', undefined],
    ]);
  });
});

describe('Machines › a machine', () => {
  it('asks the machine what it has once its view opens, and lists Update for each agent that updates itself, with "Update all"', async () => {
    const { updates, asked } = fake();
    await act(async () => root.render(<MachineAgentUpdates machine={machine('laptop')} updates={updates} />));
    await until(() => text().includes('Update agents on this machine'));
    expect(asked).toEqual(['laptop']);
    // Claude Code, Codex and WrongStack: the demo's chat and fake kinds have no updater.
    expect(document.querySelectorAll('.install-row')).toHaveLength(3);
    expect(button(/^Update all$/)).toBeTruthy();
    // One filled button per list: "Update all"; each row's Update is the plain one, Check the quiet one.
    expect([...document.querySelectorAll('[data-machine-agent-updates] [data-variant="primary"]')].map((b) => b.textContent)).toEqual(['Update all']);
  });

  it("shows one WrongStack row for its terminal and chat kinds, and its Update and Update all ask the terminal kind's plan", async () => {
    const both: MachineKind[] = [
      { kind: 'wrongstack-acp', name: 'WrongStack', installed: true, level: 3, program: 'wstack' },
      { kind: 'wrongstack', name: 'WrongStack', installed: true, level: 2, program: 'wstack' },
      { kind: 'codex', name: 'Codex', installed: true, level: 2, program: 'codex' },
    ];
    const { updates, planned } = fake(async () => both);
    await act(async () => root.render(<MachineAgentUpdates machine={machine('laptop')} updates={updates} />));
    await until(() => text().includes('Update agents on this machine'));
    expect([...document.querySelectorAll('.install-row')].map((r) => r.querySelector('span')?.textContent)).toEqual(['Codex', 'WrongStack']);
    const row = [...document.querySelectorAll('.install-row')].find((r) => r.textContent?.includes('WrongStack'))!;
    await act(async () => { [...row.querySelectorAll('button')].find((b) => b.textContent === 'Update')!.click(); });
    await until(() => planned.length > 0);
    expect(planned).toEqual(['laptop:wrongstack']);
    await act(async () => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    planned.length = 0;
    await act(async () => { button(/^Update all$/)!.click(); });
    await until(() => button(/^Update \d+ agents?$/)?.disabled === false);
    expect(planned.sort()).toEqual(['laptop:codex', 'laptop:wrongstack']);
  });

  // ADR-0166 Amendment A (finding 2 of the Linux real run): no "Check for update" for a kind whose machine would refuse the check.
  it('offers Check only for the agents the machine says can check, and Update for every one', async () => {
    const said: MachineKind[] = [
      { kind: 'claude-code', name: 'Claude Code', installed: true, level: 2, program: 'claude', selfUpdate: true },
      { kind: 'wrongstack', name: 'WrongStack', installed: true, level: 2, program: 'wstack', selfUpdate: true, updateCheck: true },
    ];
    const { updates } = fake(async () => said);
    await act(async () => root.render(<MachineAgentUpdates machine={machine('laptop')} updates={updates} />));
    await until(() => text().includes('Update agents on this machine'));
    const buttons = (name: string) => [...[...document.querySelectorAll('.install-row')].find((r) => r.textContent?.includes(name))!.querySelectorAll('button')].map((b) => b.textContent);
    expect(buttons('Claude Code')).toEqual(['Update']);
    expect(buttons('WrongStack')).toEqual(['Check for update', 'Update']);
  });

  it('says so when the machine does not answer, or has nothing that updates itself, and draws nothing on a machine that cannot', async () => {
    await act(async () => root.render(<MachineAgentUpdates machine={machine('laptop')} updates={fake(async () => { throw new Error('gone'); }).updates} />));
    await until(() => text().includes("didn't say"));
    expect(text()).toContain("This machine didn't say which agents it has.");
    await act(async () => root.render(<MachineAgentUpdates machine={machine('vps')} updates={fake(async () => demoSettingsKinds.filter((k) => k.kind.startsWith('registry-'))).updates} />));
    await until(() => text().includes('No agent on this machine updates itself.'));
    const old = fake();
    await act(async () => root.render(<MachineAgentUpdates machine={machine('old', [])} updates={old.updates} />));
    expect(host.innerHTML).toBe('');
    expect(old.asked).toEqual([]);
  });
});

describe('Update all agents', () => {
  it('shows only with two machines that can, asks nobody before the press, then leaves out a machine that does not answer', async () => {
    const one = fake();
    await act(async () => root.render(<UpdateAllAgentsButton machines={[machine('laptop'), machine('old', [])]} updates={one.updates} />));
    expect(button(/^Update all agents$/)).toBeUndefined();
    const { updates, asked, planned } = fake(async (node) => { if (node === 'gone') throw new Error('gone'); return demoSettingsKinds.slice(0, 2); });
    await act(async () => root.render(<UpdateAllAgentsButton machines={[machine('laptop'), machine('vps'), machine('gone')]} updates={updates} />));
    expect(asked).toEqual([]);
    await act(async () => { button(/^Update all agents$/)!.click(); });
    await until(() => text().includes('Update all agents on 2 machines?'));
    expect(asked.sort()).toEqual(['gone', 'laptop', 'vps']);
    await until(() => button(/^Update \d+ agents?$/)?.disabled === false);
    expect(planned.map((p) => p.split(':')[0]).filter((n, i, a) => a.indexOf(n) === i).sort()).toEqual(['laptop', 'vps']);
  });

  it('says so when no machine has an agent that updates itself', async () => {
    const { updates } = fake(async () => []);
    await act(async () => root.render(<UpdateAllAgentsButton machines={[machine('laptop'), machine('vps')]} updates={updates} />));
    await act(async () => { button(/^Update all agents$/)!.click(); });
    await until(() => text().includes('No machine has an agent that updates itself.'));
    expect(document.querySelector('[role="dialog"]')).toBeNull();
  });
});

describe('Settings → Agents', () => {
  it('links to the machine\'s own view instead of listing the updates, and offers no "Update all agents"', async () => {
    const { updates } = fake();
    await act(async () => root.render(<AgentsSettings machines={[machine('laptop'), machine('vps')]} loadKinds={updates.loadKinds as never} selfUpdates={updates.selfUpdates} />));
    await until(() => !!document.querySelector('[data-self-update-link]'));
    const link = document.querySelector('[data-self-update-link] a');
    expect(link?.getAttribute('href')).toBe('#/machines/laptop');
    expect(link?.textContent).toBe('Machines › laptop');
    expect(text()).not.toContain('Update agents on this machine');
    expect(button(/^Update all agents$/)).toBeUndefined();
  });
});

describe('a machine\'s page', () => {
  it('shows the updates of the machine a link chose, under the cards', async () => {
    const { updates, asked } = fake();
    await act(async () => root.render(<NetworkView machines={[machine('laptop'), machine('vps')]} agents={[]} hubName="hub" focus="vps" agentUpdates={updates} />));
    await until(() => text().includes('Update agents on this machine'));
    expect(asked).toEqual(['vps']);
    expect(button(/^Update all agents$/)).toBeTruthy();
    await act(async () => root.render(<NetworkView machines={[machine('laptop'), machine('vps')]} agents={[]} hubName="hub" agentUpdates={updates} />));
    expect(document.querySelector('[data-machine-agent-updates]')).toBeNull();
  });

  it('offers nothing on an offline machine, while the link is down, or without the owner\'s updates', async () => {
    const { updates, asked } = fake();
    const two = [machine('laptop'), machine('away', [SELF], false)];
    for (const props of [{ focus: 'away', agentUpdates: updates }, { focus: 'laptop', agentUpdates: updates, live: false }, { focus: 'laptop' }]) {
      await act(async () => root.render(<NetworkView machines={two} agents={[]} hubName="hub" {...props} />));
      expect(document.querySelector('[data-machine-agent-updates]')).toBeNull();
    }
    expect(button(/^Update all agents$/)).toBeUndefined();
    expect(asked).toEqual([]);
  });
});
