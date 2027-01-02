// @vitest-environment jsdom
// t-6005: Set up a flow starts a role's agent for a part nobody runs, as the Team tab does, and the owner gives it the role from the part.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { CommandBody } from '../net/live';
import { runHex, teamKey, type TeamV } from '../net/team';
import { forgetRoleStarts, noteRoleStart } from '../net/teamStart';
import { GiveContext, type GiveApi, type StartForTask } from '../components/GiveTask';
import { TeamContext, type TeamSource } from '../components/teamSource';
import { fixedFlowSource } from './flowDemo';
import type { FlowSource } from './flowSource';
import { PartRoleStart } from './PartRoleStart';
import { SetupFlowDialog } from './SetupFlow';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const AT = new Date(2026, 11, 11, 14, 0).getTime();
const run = (byte: number) => new Uint8Array(16).fill(byte);
const hex = (byte: number) => runHex(run(byte))!;
const agent = (id: string, extra: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: `m1/${id}`, name: `${id} name`, accent: '#888', kind: 'claude', machine: 'm1',
  machineId: 'm1', workspace: '', state: 'idle', preview: '', projectId: 'p', firstRunId: hex(7), runId: run(17), ...extra });
const team: TeamV = { projectId: 'p', writer: '', version: '4', members: [] };
const starter: StartForTask = {
  projects: [{ node: 'm1', projectId: 'p', label: 'proj', path: '/w/proj' }],
  machines: [{ id: 'm1', name: 'm1', online: true } as StartForTask['machines'][number]],
  loadKinds: async () => [],
  inspect: async (_n, path) => ({ path, projectId: 'p', gitRoot: path, branch: 'main', portable: false }),
  launch: async () => ({ agentId: 'agent-7' }),
};

let host: HTMLElement;
let root: Root;
let sent: { node: string; body: CommandBody }[];
beforeEach(() => { setLanguage('en'); sent = []; host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); forgetRoleStarts(); document.body.innerHTML = ''; });

function show(agents: AgentTileModel[], o: { start?: StartForTask | null; owner?: boolean; team?: TeamV; source?: FlowSource; unanswered?: boolean } = {}) {
  const source: TeamSource = { teams: new Map([[teamKey('p', ''), o.team ?? team]]), agents, online: new Set(['m1']), speaks: () => true,
    ...(o.owner === false ? {} : { send: async (r: { node: string; body: CommandBody }) => { sent.push(r); if (o.unanswered) throw { code: "node.timeout" }; } }) };
  const start = o.start === undefined ? starter : o.start;
  const give = { agents, machines: [], send: async () => ({ ok: true, queued: false }), ...(start ? { start } : {}) } as GiveApi;
  // The live source has no startRole of its own (the demo's).
  act(() => root.render(<GiveContext.Provider value={give}><TeamContext.Provider value={source}>
    <SetupFlowDialog source={o.source ?? fixedFlowSource('p', AT)} flowKey="p" onClose={() => {}} />
  </TeamContext.Provider></GiveContext.Provider>));
}
const part = (slot: string) => document.querySelector(`[data-flow-part="${slot}"]`);
const click = async (el: Element | null | undefined) => { expect(el).toBeTruthy(); await act(async () => { (el as HTMLElement).click(); }); };

describe('Start for a role from Set up a flow', () => {
  it('is offered where the Team tab offers it: the owner\'s window, able to start an agent in a folder of the project', () => {
    show([], { start: null });
    expect(part('reviewer')?.querySelector('[data-flow-part-start]')).toBeNull();
    show([], { owner: false });
    expect(part('reviewer')?.querySelector('[data-flow-part-start]')).toBeNull();
    show([]);
    expect(part('reviewer')?.querySelector('[data-flow-part-start]')?.textContent).toBe('Start');
    // The developer runs: no way on is offered for it.
    expect(part('developer')?.querySelector('[data-flow-part-start]')).toBeNull();
  });

  it('opens the ordinary start window with the role\'s preset, over Set up', async () => {
    show([]);
    await click(part('reviewer')?.querySelector('[data-flow-part-start]'));
    expect(document.querySelector('[data-start-ready]')?.getAttribute('data-start-ready')).toBe('role-reviewer');
    expect(document.querySelector('[data-flow-setup]')).toBeTruthy();
    expect(document.querySelector('[data-start-ready-intro]')?.textContent).toContain('give it the role below, in Set up a flow.');
    expect(document.querySelector('[data-start-stacked]')).toBeTruthy();
    expect(sent).toEqual([]);
  });

  it('follows the start on the part, and gives the role only on the owner\'s click', async () => {
    noteRoleStart('m1/agent-7', { projectId: 'p' }, 'reviewer');
    show([]);
    expect(part('reviewer')?.querySelector('[data-flow-part-started]')?.getAttribute('data-flow-part-started')).toBe('starting');
    expect(part('reviewer')?.textContent).toContain('New ReviewerStarting');
    show([agent('agent-7', { runId: undefined })]);
    expect(part('reviewer')?.querySelector('[data-flow-part-started]')?.getAttribute('data-flow-part-started')).toBe('waiting');
    show([agent('agent-7')]);
    expect(sent).toEqual([]);
    await click(part('reviewer')?.querySelector('[data-flow-part-give]'));
    const set = agora.v1.CommandRequest.decode(agora.v1.CommandRequest.encode(sent[0]!.body).finish()).teamRoleSet!;
    expect([set.agent?.agentId, set.role, String(set.expectedTeamVersion)]).toEqual(['agent-7', agora.v1.TeamRole.TEAM_ROLE_REVIEWER, '4']);
    expect(part('reviewer')?.querySelector('[data-flow-part-started]')).toBeNull();
  });

  it('says that an agent runs again under a run its role is not given to, and gives it on the owner\'s click only (t-17060)', async () => {
    const held: TeamV = { ...team, members: [{ identity: { node: 'm1', agent: 'agent-7', firstRun: hex(7) }, role: 'reviewer' }] };
    const base = fixedFlowSource('p', AT);
    const source = { ...base, team: () => ({ version: '4', agents: [], roles: [
      { role: 'reviewer', agent: { node: 'm1', name: 'agent-7 name', machine: 'm1', running: false, again: true } }] }) } as FlowSource;
    show([agent('agent-7')], { team: held, source });
    expect(part('reviewer')?.textContent).toContain('running again, but its role is still with its earlier run');
    expect(part('reviewer')?.textContent).not.toContain('not running');
    expect(part('reviewer')?.querySelector('[data-flow-part-start]')).toBeTruthy();
    expect(sent).toEqual([]);
    await click(part('reviewer')?.querySelector('[data-flow-part-again]'));
    const set = agora.v1.CommandRequest.decode(agora.v1.CommandRequest.encode(sent[0]!.body).finish()).teamRoleSet!;
    expect([set.agent?.agentId, set.role, runHex(set.expectedRunId), String(set.expectedTeamVersion)]).toEqual(['agent-7', agora.v1.TeamRole.TEAM_ROLE_REVIEWER, hex(17), '4']);
    // Another window, not the owner's, reads the same words and has no button.
    show([agent('agent-7')], { team: held, source, owner: false });
    expect(part('reviewer')?.textContent).toContain('its earlier run');
    expect(part('reviewer')?.querySelector('[data-flow-part-again]')).toBeNull();
  });

  it('ignores rapid double-click on Give role before re-render (F516930)', () => {
    const send = vi.fn(() => new Promise<void>(() => {}));
    noteRoleStart('m1/agent-7', { projectId: 'p' }, 'reviewer');
    const source: TeamSource = {
      teams: new Map([[teamKey('p', ''), { projectId: 'p', writer: '', version: '4', members: [] }]]),
      agents: [agent('agent-7')],
      online: new Set(['m1']),
      speaks: () => true,
      send,
    };
    act(() => root.render(<TeamContext.Provider value={source}><PartRoleStart flowKey="p" role="reviewer" /></TeamContext.Provider>));
    const btn = host.querySelector('[data-flow-part-give]') as HTMLButtonElement;
    act(() => {
      btn.click();
      btn.click();
    });
    expect(send).toHaveBeenCalledTimes(1);
  });

  it('clears busy and invalidates stale send when send drops and recovers (F517001)', async () => {
    let rejectStale!: (e: unknown) => void;
    const staleSend = vi.fn(() => new Promise<void>((_, rej) => { rejectStale = rej; }));
    const freshSend = vi.fn(async () => {});
    noteRoleStart('m1/agent-7', { projectId: 'p' }, 'reviewer');
    const renderWith = (send?: TeamSource['send']) => {
      const source: TeamSource = {
        teams: new Map([[teamKey('p', ''), team]]),
        agents: [agent('agent-7')],
        online: new Set(['m1']),
        speaks: () => true,
        ...(send ? { send } : {}),
      };
      act(() => root.render(<TeamContext.Provider value={source}><PartRoleStart flowKey="p" role="reviewer" /></TeamContext.Provider>));
    };

    renderWith(staleSend);
    await act(async () => { (host.querySelector('[data-flow-part-give]') as HTMLButtonElement).click(); });
    expect((host.querySelector('[data-flow-part-give]') as HTMLButtonElement).disabled).toBe(true);

    renderWith(undefined);
    renderWith(freshSend);
    const btn2 = host.querySelector('[data-flow-part-give]') as HTMLButtonElement;
    expect(btn2.disabled).toBe(false);

    await act(async () => { rejectStale(new Error('stale')); });
    expect(host.querySelector('[role="alert"]')).toBeNull();

    await act(async () => { btn2.click(); });
    expect(freshSend).toHaveBeenCalledTimes(1);
  });
});

it('gives a running agent the role only after a choice and confirms that agent in the signed flow', async () => {
  const base = fixedFlowSource('p', AT);
  const enable = vi.fn(async () => {});
  const source: FlowSource = { ...base, enable };
  const agents = [agent('agent-7'), agent('agent-8'), agent('away', { machineId: 'offline' }), agent('other', { projectId: 'other' })];
  show(agents, { source, start: null });
  const choice = () => part('reviewer')!.querySelector<HTMLSelectElement>('[data-flow-running]')!;
  const give = () => part('reviewer')!.querySelector<HTMLButtonElement>('[data-flow-running-give]')!;
  expect(choice()).toBeTruthy();
  expect(choice().options).toHaveLength(3);
  expect(choice().value).toBe('');
  const pick = () => act(() => { choice().selectedIndex = 2; choice().dispatchEvent(new Event('change', { bubbles: true })); });
  pick();
  expect(sent).toHaveLength(0);
  expect(part('reviewer')!.textContent).toContain('keeps the role');
  agents[1] = agent('agent-8', { runId: run(18) });
  show(agents, { source });
  expect(choice().value).toBe('');
  pick();
  await click(give());
  const set = agora.v1.CommandRequest.decode(agora.v1.CommandRequest.encode(sent[0]!.body).finish()).teamRoleSet!;
  expect([set.agent?.agentId, set.role, runHex(set.expectedRunId), String(set.expectedTeamVersion)]).toEqual(['agent-8', agora.v1.TeamRole.TEAM_ROLE_REVIEWER, hex(18), '4']);
  const before = base.team!('p')!;
  const who = { node: 'm1', agent: 'agent-8', firstRun: hex(7), name: 'agent-8 name', machine: 'm1', running: true };
  show(agents, { source: { ...source, team: () => ({ ...before, version: '5', agents: [...before.agents, who] }) } });
  await click(document.querySelector('[data-flow-start]'));
  await act(async () => { await new Promise(resolve => setTimeout(resolve, 25)); });
  expect(document.querySelector('[data-flow-sign-confirm]')?.textContent).toContain(who.name);
  expect(enable).not.toHaveBeenCalled();
  await click(document.querySelector('[data-flow-sign-go]'));
  expect(enable).toHaveBeenCalledWith(expect.anything(), expect.objectContaining({ bindings: expect.arrayContaining([
    { slot: 'reviewer', agent: { node: who.node, agent: who.agent, firstRun: who.firstRun, name: who.name } },
  ]) }));
});

it('does not offer running agents to a viewer or with stale team data', () => {
  show([agent('agent-7')], { owner: false });
  expect(document.querySelector('[data-flow-running]')).toBeNull();
  show([agent('agent-7')], { team: { ...team, stale: true } });
  expect(document.querySelector('[data-flow-running]')).toBeNull();
});

it('warns before giving a role to an agent that acts without asking', () => {
  show([agent('agent-7', { skipsPermissions: true })]);
  const choice = part('reviewer')!.querySelector<HTMLSelectElement>('[data-flow-running]')!;
  expect(choice.options[1]?.textContent).toContain('without asking');
  act(() => { choice.selectedIndex = 1; choice.dispatchEvent(new Event('change', { bubbles: true })); });
  expect(part('reviewer')?.textContent).toContain('giving tasks to it will be refused');
  expect(sent).toHaveLength(0);
});

it('a lost role reply waits for the chosen identity, never another holder of that role', async () => {
  const base = fixedFlowSource('p', AT);
  const a = agent('agent-7');
  show([a], { source: base, unanswered: true });
  const choice = part('reviewer')!.querySelector<HTMLSelectElement>('[data-flow-running]')!;
  act(() => { choice.selectedIndex = 1; choice.dispatchEvent(new Event('change', { bubbles: true })); });
  await click(part('reviewer')!.querySelector('[data-flow-running-give]'));
  const current = base.team!('p')!;
  const update = (firstRun: string) => show([a], { source: { ...base, team: () => ({ ...current, version: '5',
    roles: [...current.roles, { role: 'reviewer', agent: { node: 'm1', name: 'another', machine: 'm1', running: true } }],
    agents: [...current.agents, { node: 'm1', agent: 'agent-7', firstRun, name: a.name, machine: 'm1', running: true }] }) } });
  update(hex(8));
  const binding = () => part('reviewer')!.querySelector('select')!.value;
  expect(binding()).toBe('');
  expect(document.querySelector<HTMLButtonElement>('[data-flow-start]')?.disabled).toBe(true);
  update(hex(7));
  expect(binding()).toBe(JSON.stringify(['m1', 'agent-7', hex(7)]));
  expect(sent).toHaveLength(1);
});
