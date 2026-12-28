// @vitest-environment jsdom
// t-2126 (ADR-0155 decision 10): Start from preset in the Team tab, and the started agent waiting for the owner to give its role.
import { TeamContext, type TeamSource } from './teamSource';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { CommandBody } from '../net/live';
import { runHex, teamKey, type TeamV } from '../net/team';
import { forgetRoleStarts, noteRoleStart, ROLE_START_WAIT_MS } from '../net/teamStart';
import type { BoardModel } from '../net/view';
import { GiveContext, type GiveApi, type StartForTask } from './GiveTask';
import { ProjectTeam } from './ProjectTeam';
import { RoleStart } from './roleStart';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const run = (byte: number) => new Uint8Array(16).fill(byte);
const hex = (byte: number) => runHex(run(byte))!;
const board: BoardModel = { projectId: 'p', project: 'proj', folders: [], tasks: [], leases: [] };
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
beforeEach(() => {
  setLanguage('en');
  sent = [];
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  vi.useRealTimers();
  host.remove();
  forgetRoleStarts();
});

function show(agents: AgentTileModel[], start: StartForTask | null = starter, held: TeamV = team) {
  const source: TeamSource = { teams: new Map([[teamKey('p', ''), held]]), agents, online: new Set(['m1']), speaks: () => true,
    send: async (r) => { sent.push(r); } };
  const give = { agents, machines: [], send: async () => ({ ok: true, queued: false }), ...(start ? { start } : {}) } as GiveApi;
  act(() => root.render(<GiveContext.Provider value={give}><TeamContext.Provider value={source}><ProjectTeam board={board} machines={[]} /></TeamContext.Provider></GiveContext.Provider>));
}
const click = async (el: Element | null | undefined) => { expect(el).toBeTruthy(); await act(async () => { (el as HTMLElement).click(); }); };

describe('Start from preset in Team', () => {
  it('is offered only in a window that can start an agent in a folder of the project', () => {
    show([], null);
    expect(document.querySelector('[data-team-start-open]')).toBeNull();
    show([], { ...starter, machines: [{ id: 'm1', name: 'm1', online: false } as StartForTask['machines'][number]] });
    expect(document.querySelector('[data-team-start-open]')).toBeNull();
    show([]);
    expect(document.querySelector('[data-team-start-open]')?.textContent).toBe('Start an agent with a role');
  });

  it('asks for the role, then opens the ordinary start window with that role\'s preset', async () => {
    show([]);
    await click(document.querySelector('[data-team-start-open]'));
    expect(document.querySelector('[data-team-dialog="start"] [data-team-role="developer"]')?.getAttribute('aria-checked')).toBe('true');
    await click(document.querySelector('[data-team-dialog="start"] [data-team-role="reviewer"]'));
    await click(document.querySelector('[data-team-start-continue]'));
    expect(document.querySelector('[data-team-dialog="start"]')).toBeNull();
    expect(document.querySelector('[data-start-ready]')?.getAttribute('data-start-ready')).toBe('role-reviewer');
    expect(document.querySelector('[data-start-ready-intro]')?.textContent).toMatch(/^Reviewer is one of your agents, started for this role\./);
    expect(sent).toEqual([]);
  });

  it('lists the started agent until it is there, and the role is given only by the owner\'s click', async () => {
    noteRoleStart('m1/agent-7', board, 'reviewer');
    show([]);
    const row = () => document.querySelector('[data-team-start="m1/agent-7"]');
    expect(row()?.getAttribute('data-team-start-state')).toBe('starting');
    expect([...row()!.querySelectorAll('span')].map((s) => s.textContent)).toContain('New Reviewer');
    expect(row()?.textContent).toContain('Starting');
    show([agent('agent-7', { runId: undefined })]);
    expect(row()?.getAttribute('data-team-start-state')).toBe('waiting');
    expect(row()?.textContent).toContain('Waiting to connect');
    expect(row()?.querySelector('[data-team-action="give-started"]')).toBeNull();
    show([agent('agent-7')]);
    expect(sent).toEqual([]);
    await click(row()?.querySelector('[data-team-action="give-started"]'));
    const set = agora.v1.CommandRequest.decode(agora.v1.CommandRequest.encode(sent[0]!.body).finish()).teamRoleSet!;
    expect([set.agent?.agentId, runHex(set.agent?.firstRunId), runHex(set.expectedRunId), set.role, String(set.expectedTeamVersion)])
      .toEqual(['agent-7', hex(7), hex(17), agora.v1.TeamRole.TEAM_ROLE_REVIEWER, '4']);
    // Given: the start is forgotten, and the agent shows as a member once the team says so.
    expect(row()).toBeNull();
  });

  it('keeps the start when the writer refuses, and forgets it when asked', async () => {
    noteRoleStart('m1/agent-7', board, 'leader');
    const source: TeamSource = { teams: new Map([[teamKey('p', ''), team]]), agents: [agent('agent-7')], online: new Set(['m1']), speaks: () => true,
      send: async () => { throw Object.assign(new Error(), { code: 'protocol.invalid_message', params: { field: 'team_version' } }); } };
    act(() => root.render(<GiveContext.Provider value={{ agents: [], machines: [], send: async () => ({ ok: true, queued: false }), start: starter } as GiveApi}>
      <TeamContext.Provider value={source}><ProjectTeam board={board} machines={[]} /></TeamContext.Provider></GiveContext.Provider>));
    const row = () => document.querySelector('[data-team-start="m1/agent-7"]');
    expect(row()?.querySelector('[data-team-action="give-started"]')?.textContent).toBe('Make leader');
    await click(row()?.querySelector('[data-team-action="give-started"]'));
    expect(row()).toBeTruthy();
    expect(document.querySelector('[role=alert]')?.textContent).toContain('Someone changed the team first. Look at it again, then choose again.');
    await click(row()?.querySelector('[data-team-action="forget-start"]'));
    expect(row()).toBeNull();
  });

  it('removes expired starts from an unchanged Team tab, one deadline at a time', () => {
    vi.useFakeTimers();
    const now = Date.now();
    noteRoleStart('m1/agent-7', board, 'reviewer', now - ROLE_START_WAIT_MS + 1000);
    noteRoleStart('m1/agent-8', board, 'developer', now - ROLE_START_WAIT_MS + 2000);
    show([]);
    const rows = () => [...host.querySelectorAll('[data-team-start]')].map((row) => row.getAttribute('data-team-start'));
    expect(rows()).toEqual(['m1/agent-7', 'm1/agent-8']);
    act(() => { vi.advanceTimersByTime(1100); });
    expect(rows()).toEqual(['m1/agent-8']);
    act(() => { vi.advanceTimersByTime(1000); });
    expect(rows()).toEqual([]);
  });

  it('accepts inspected folder projectId differing by case or .git suffix in RoleStart', async () => {
    const launch = vi.fn(async () => ({ agentId: 'a1' }));
    const s = {
      projects: [{ node: 'n1', projectId: 'github.com/org/repo#1', label: 'laptop · repo', path: '/w' }],
      machines: [{ id: 'n1', name: 'laptop', os: 'linux', online: true }],
      loadKinds: async () => [{ kind: 'codex', name: 'Codex', installed: true }],
      loadAccounts: async () => [],
      inspect: async () => ({ path: '/w', projectId: 'github.com/Org/Repo.git#1', gitRoot: '/w', branch: 'main', portable: false }),
      list: async () => ({ items: [] }),
      trust: async () => true,
      askApproval: async () => ({ approved: true }),
      launch,
    } as unknown as StartForTask;
    await act(async () => {
      root.render(<RoleStart
        starter={s}
        choices={{ projects: [...s.projects], machines: [...s.machines] }}
        target={{ projectId: 'github.com/org/repo#1' }}
        projectId="github.com/org/repo#1"
        role="developer"
        onClose={() => {}}
      />);
    });
    const useFolder = [...document.body.querySelectorAll('button')].find((b) => b.textContent === 'Use this folder')!;
    await act(async () => { useFolder.click(); });
    const startBtn = [...document.body.querySelectorAll('button')].find((b) => b.textContent?.includes('Start'))!;
    await act(async () => { startBtn.click(); });
    expect(launch).toHaveBeenCalledTimes(1);
  });
});
