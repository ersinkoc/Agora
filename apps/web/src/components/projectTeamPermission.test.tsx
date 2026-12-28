// @vitest-environment jsdom
// t-2128 (ADR-0155 slice 2): the owner allows the leader from the Team tab, only where the board's writer keeps the permission and the
// leader runs now; the window sends one signed TeamGrantSet to that writer, at the team version it holds, for the leader's bound run.
import { TeamContext, type TeamSource } from './teamSource';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { CommandBody } from '../net/live';
import { runHex, teamKey, type TeamV } from '../net/team';
import { grantOffered, LEADER_GIVE_CAPABILITY, MOVE_ON_QUOTA_CAPABILITY, moveOnQuotaOffered, type GrantRequest } from '../net/teamGrant';
import { setStartGrantAccess, START_GRANT_CAPABILITY } from '../net/startGrant';
import type { BoardModel, MachineModel } from '../net/view';
import { GiveContext, type StartForTask } from './GiveTask';
import { ProjectTeam } from './ProjectTeam';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const run = (byte: number) => new Uint8Array(16).fill(byte);
const hex = (byte: number) => runHex(run(byte))!;
const board: BoardModel = { projectId: 'p', project: 'proj', folders: [], tasks: [], leases: [] };
const agent = (id: string, first: number, live: number, extra: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: `m1/${id}`, name: `${id} name`,
  accent: '#888', kind: 'claude', machine: 'm1', machineId: 'm1', workspace: '', state: 'idle', preview: '', projectId: 'p', firstRunId: hex(first),
  runId: run(live), ...extra });
const team: TeamV = { projectId: 'p#folded', writer: '', version: '9007199254740993', members: [
  { identity: { node: 'm1', agent: 'agent-1', firstRun: hex(1) }, role: 'leader', boundRun: hex(11) },
] };

let host: HTMLElement;
let root: Root;
let sent: { node: string; body: CommandBody }[];
let signed: GrantRequest[];
beforeEach(() => {
  setLanguage('en');
  sent = [];
  signed = [];
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  setStartGrantAccess(undefined);
  document.body.innerHTML = '';
});

const SET = { projectId: 'p#folded', end: false } as agora.v1.TeamGrantSet.$Properties;
function show(extra: Partial<TeamSource> = {}, agents = [agent('agent-1', 1, 11)], held: TeamV = team, start?: StartForTask) {
  const source: TeamSource = { teams: new Map([[teamKey('p', ''), held]]), agents, online: new Set(['m1']), speaks: () => true,
    send: async (r) => { sent.push(r); },
    grants: { offered: (b) => !b.writer, sign: async (r) => { signed.push(r); return r.actions.length ? SET : undefined; } }, ...extra };
  act(() => root.render(<TeamContext.Provider value={source}>
    <GiveContext.Provider value={start ? { agents, machines: start.machines, start, send: async () => ({ ok: true, queued: false }) } : undefined}>
      <ProjectTeam board={board} machines={[]} />
    </GiveContext.Provider>
  </TeamContext.Provider>));
}
const open = () => document.querySelector<HTMLButtonElement>('[data-team-permission-open]');
const click = async (el: Element | null | undefined) => { expect(el).toBeTruthy(); await act(async () => { (el as HTMLElement).click(); }); };

describe('allowing the leader from the Team tab', () => {
  it('signs the leader\'s current run at the held version, then sends it to the board\'s writer', async () => {
    show();
    expect(open()?.textContent).toBe('Allow the leader…');
    await click(open());
    expect(document.querySelector('[data-team-dialog="permission"]')?.textContent).toContain('agent-1 name');
    await click(document.querySelector('[data-team-permission-confirm]'));
    expect(signed).toEqual([{ projectId: 'p#folded', leader: { node: 'm1', agent: 'agent-1', firstRun: hex(1) }, boundRun: hex(11),
      heldVersion: '9007199254740993', actions: ['create', 'give'], hours: 4, includeSkipPermissions: false }]);
    expect(sent).toEqual([{ node: '', body: { teamGrantSet: SET } }]);
    expect(document.querySelector('[data-team-dialog="permission"]')).toBeNull();
  });

  it('keeps the dialog open with the writer\'s refusal', async () => {
    show({ send: async () => { throw { code: 'protocol.invalid_message', params: { field: 'expected_team_version' } }; } });
    await click(open());
    await click(document.querySelector('[data-team-permission-confirm]'));
    expect(document.querySelector('[data-team-dialog="permission"] [role="alert"]')?.textContent).toBe('Someone changed the team first. Look at it again, then choose again.');
  });

  it('is not offered where the writer keeps no permission, without a device key, or while the leader is not running', () => {
    show({ grants: { offered: () => false, sign: async () => SET } });
    expect(open()).toBeNull();
    show({ grants: undefined });
    expect(open()).toBeNull();
    show({}, [agent('agent-1', 1, 11, { closed: true })]);
    expect(open()).toBeNull();
    show({ send: undefined });
    expect(open()).toBeNull();
    show({}, undefined, { ...team, members: [], stale: true });
    expect(open()).toBeNull();
  });
});

describe('the permission in force', () => {
  const now = Date.now();
  const grant = { leader: team.members[0]!.identity, boundRun: hex(11), actions: ['create', 'give', 'move_on_quota'], includeSkipPermissions: true,
    issuedAtMs: now - 60_000, expiresAtMs: now + 3_600_000 };
  const state = () => document.querySelector<HTMLElement>('[data-team-permission]')?.dataset.teamPermission;

  it('says the leader may do nothing until allowed', () => {
    show();
    expect(state()).toBe('none');
    expect(document.querySelector('[data-team-permission]')?.textContent).toContain('A role alone allows nothing.');
    expect(document.querySelector('[data-team-permission-remove]')).toBeNull();
  });

  it('lists what the leader may do and until when, renews with it, and removes it at the held version', async () => {
    show({}, undefined, { ...team, grant });
    expect(state()).toBe('in-force');
    const text = document.querySelector('[data-team-permission]')?.textContent ?? '';
    for (const words of ['Create tasks', 'Give open tasks to agents', 'Move a task when an agent\'s plan runs out', 'Also to agents that act without asking']) {
      expect(text).toContain(words);
    }
    expect(document.querySelector('[data-team-permission-until]')?.textContent).toMatch(/^Until /);
    expect(open()?.textContent).toBe('Renew');
    await click(open());
    // move_on_quota is shown, never offered: renewing keeps what the dialog offers.
    const boxes = [...document.querySelectorAll<HTMLInputElement>('[data-team-permission-action]')];
    expect(boxes.map((b) => [b.dataset.teamPermissionAction, b.checked])).toEqual([['create', true], ['give', true], ['take_back_stale', false]]);
    expect(document.querySelector<HTMLInputElement>('[data-team-permission-skip]')?.checked).toBe(true);
    await click(document.querySelector('[data-team-permission-confirm]'));
    expect(signed[0]).toMatchObject({ actions: ['create', 'give'], includeSkipPermissions: true, heldVersion: '9007199254740993' });
    await click(document.querySelector('[data-team-permission-remove]'));
    const end = agora.v1.TeamGrantSet.decode(agora.v1.TeamGrantSet.encode(sent[1]!.body.teamGrantSet!).finish());
    expect([sent[1]!.node, end.projectId, end.end, end.expectedTeamVersion.toString(), end.grant]).toEqual(['', 'p#folded', true, '9007199254740993', null]);
  });

  it('offers move_on_quota where the board\'s writer acts on it, and signs it when ticked', async () => {
    show({ grants: { offered: () => true, movesOnQuota: (b) => !b.writer, sign: async (r) => { signed.push(r); return SET; } } }, undefined, { ...team, grant });
    await click(open());
    const box = document.querySelector<HTMLInputElement>('[data-team-permission-action="move_on_quota"]');
    expect(box?.checked).toBe(true);
    await click(document.querySelector('[data-team-permission-confirm]'));
    expect(signed[0]).toMatchObject({ actions: ['create', 'give', 'move_on_quota'] });
  });

  it('asks for a renewal once it expired, and for a new one when it names an earlier run', () => {
    show({}, undefined, { ...team, grant: { ...grant, expiresAtMs: now - 1 } });
    expect(state()).toBe('expired');
    expect(open()?.textContent).toBe('Renew');
    expect(document.querySelector('[data-team-permission-remove]')).not.toBeNull();
    show({}, undefined, { ...team, grant: { ...grant, boundRun: hex(9) } });
    expect(state()).toBe('other-run');
    expect(open()?.textContent).toBe('Allow the leader…');
    expect(document.querySelector('[data-team-permission-remove]')).toBeNull();
  });

  it('warns that choosing another leader ends it', async () => {
    show({}, [agent('agent-1', 1, 11), agent('agent-5', 5, 15)], { ...team, grant });
    await click([...document.querySelectorAll('button')].find((b) => b.textContent === 'Change leader'));
    await click(document.querySelector('[data-team-candidate="m1/agent-5"]'));
    expect(document.querySelector('[data-team-confirm-permission]')?.textContent).toBe('What the leader may do now ends with this change.');
  });

  it('is not shown to a window that cannot change it', () => {
    show({ grants: undefined }, undefined, { ...team, grant });
    expect(state()).toBeUndefined();
  });
});

describe('where the window offers it', () => {
  const nodes = [{ id: 'm1', capabilities: [LEADER_GIVE_CAPABILITY] }, { id: 'm2', capabilities: ['team.v1'] }, { id: 'm3' }];
  it('asks the hub for the shared board and the board\'s own node for a local one', () => {
    expect(grantOffered({}, [LEADER_GIVE_CAPABILITY], [])).toBe(true);
    expect(grantOffered({}, ['team.v1'], nodes)).toBe(false);
    expect(grantOffered({ writer: { id: 'm1' } }, [], nodes)).toBe(true);
    expect(grantOffered({ writer: { id: 'm2' } }, [LEADER_GIVE_CAPABILITY], nodes)).toBe(false);
    expect(grantOffered({ writer: { id: 'm3' } }, [LEADER_GIVE_CAPABILITY], nodes)).toBe(false);
    expect(grantOffered({ writer: { id: 'm9' } }, [LEADER_GIVE_CAPABILITY], nodes)).toBe(false);
  });

  it('offers move_on_quota only where the same writer keeps the permission and acts on that action', () => {
    const both = [LEADER_GIVE_CAPABILITY, MOVE_ON_QUOTA_CAPABILITY];
    const quota = [{ id: 'm1', capabilities: both }, { id: 'm2', capabilities: [MOVE_ON_QUOTA_CAPABILITY] }, { id: 'm3', capabilities: [LEADER_GIVE_CAPABILITY] }];
    expect(moveOnQuotaOffered({ writer: { id: 'm1' } }, [], quota)).toBe(true);
    expect(moveOnQuotaOffered({ writer: { id: 'm2' } }, both, quota)).toBe(false);
    expect(moveOnQuotaOffered({ writer: { id: 'm3' } }, both, quota)).toBe(false);
    // The shared board: the hub's word, which it gives only once its board acts on it (S8).
    expect(moveOnQuotaOffered({}, both, quota)).toBe(true);
    expect(moveOnQuotaOffered({}, [LEADER_GIVE_CAPABILITY], quota)).toBe(false);
  });
});

it('offers the coordinator preset only for the owner and targets with the requesting project', async () => {
  const machine = (id: string, name: string, online = true): MachineModel => ({
    id, name, online, os: 'linux', agentsRunning: 0, lastSeenMs: 0, capabilities: [START_GRANT_CAPABILITY, LEADER_GIVE_CAPABILITY],
  });
  const neverUsed = () => { throw new Error('The preset uses start grants, not the person’s start command'); };
  const start: StartForTask = {
    machines: [machine('m1', 'Project server'), machine('m2', 'Other project server'), machine('m3', 'Offline', false), machine('m4', 'Workspace only')],
    projects: [], loadKinds: neverUsed, inspect: neverUsed, launch: neverUsed,
  };
  const preset = () => [...document.querySelectorAll('button')].find((button) => button.textContent === t('coordinator-grant-open'));
  show({}, undefined, team, start);
  expect(preset()).toBeUndefined();
  setStartGrantAccess({
    projects: (node) => [{ projectId: node === 'm2' ? 'other' : team.projectId, name: 'Work', path: '/work', checkout: node !== 'm4' }],
    list: async () => [], kinds: async () => [], set: async () => undefined,
    end: async () => undefined, stopStarted: async () => undefined,
  });
  show({}, undefined, team, start);
  await click(preset());
  const dialog = document.querySelector('[data-coordinator-grant]');
  expect(dialog?.textContent).toContain('Project server');
  expect(dialog?.textContent).not.toContain('Other project server');
  expect(dialog?.textContent).not.toContain('Offline');
  expect(dialog?.textContent).not.toContain('Workspace only');
  show({}, [agent('agent-1', 1, 11, { closed: true })], team, start);
  expect(document.querySelector('[data-coordinator-grant]')).toBeNull();
});

it('closes open team dialogs when switching to a different project while mounted', async () => {
  const otherBoard: BoardModel = { projectId: 'p2', project: 'other', folders: [], tasks: [], leases: [] };
  const otherTeam: TeamV = { ...team, projectId: 'p2#folded' };
  const source: TeamSource = {
    teams: new Map([[teamKey('p', ''), team], [teamKey('p2', ''), otherTeam]]),
    agents: [agent('agent-1', 1, 11)],
    online: new Set(['m1']),
    speaks: () => true,
    send: async (r) => { sent.push(r); },
    grants: { offered: (b) => !b.writer, sign: async () => undefined },
  };
  await act(async () => {
    root.render(<TeamContext.Provider value={source}><ProjectTeam board={board} machines={[]} /></TeamContext.Provider>);
  });
  await click(open());
  expect(document.querySelector('[data-team-dialog="permission"]')).not.toBeNull();

  await act(async () => {
    root.render(<TeamContext.Provider value={source}><ProjectTeam board={otherBoard} machines={[]} /></TeamContext.Provider>);
  });
  expect(document.querySelector('[data-team-dialog="permission"]')).toBeNull();
});

it('matches coordinatorMachines across .git suffix and folded remote case (F517110)', async () => {
  const machine = (id: string, name: string): MachineModel => ({
    id, name, online: true, os: 'linux', agentsRunning: 0, lastSeenMs: 0, capabilities: [START_GRANT_CAPABILITY, LEADER_GIVE_CAPABILITY],
  });
  const neverUsed = () => { throw new Error('unused'); };
  const foldBoard: BoardModel = { projectId: 'github.com/acme/repo#root', project: 'proj', folders: [], tasks: [], leases: [] };
  const foldTeam: TeamV = {
    projectId: 'github.com/acme/repo#root', writer: '', version: '2',
    members: [{ identity: { node: 'm1', agent: 'agent-1', firstRun: hex(1) }, role: 'leader', boundRun: hex(11) }],
  };
  const start: StartForTask = {
    machines: [machine('m1', 'Exact server'), machine('m2', 'Git suffix server')],
    projects: [], loadKinds: neverUsed, inspect: neverUsed, launch: neverUsed,
  };
  setStartGrantAccess({
    projects: (node) => [{
      projectId: node === 'm1' ? 'github.com/acme/repo#root' : 'github.com/Acme/Repo.git#root',
      name: 'Work', path: '/work', checkout: true,
    }],
    list: async () => [], kinds: async () => [], set: async () => undefined,
    end: async () => undefined, stopStarted: async () => undefined,
  });
  const source: TeamSource = {
    teams: new Map([[teamKey('github.com/acme/repo#root', ''), foldTeam]]),
    agents: [agent('agent-1', 1, 11, { projectId: 'github.com/acme/repo#root' })],
    online: new Set(['m1', 'm2']),
    speaks: () => true,
    send: async () => ({}),
    grants: { offered: () => true, sign: async () => undefined },
  };
  await act(async () => {
    root.render(<TeamContext.Provider value={source}><GiveContext.Provider value={{ agents: [], machines: [], send: async () => ({ ok: true, queued: false }), start }}><ProjectTeam board={foldBoard} machines={[]} /></GiveContext.Provider></TeamContext.Provider>);
  });
  const preset = [...document.querySelectorAll('button')].find((b) => b.textContent === t('coordinator-grant-open'));
  await act(async () => { preset?.click(); });
  const dialog = document.querySelector('[data-coordinator-grant]');
  expect(dialog?.textContent).toContain('Exact server');
  expect(dialog?.textContent).toContain('Git suffix server');
});
