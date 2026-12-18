// t-2126 (ADR-0155 decision 10): role presets and the starts the Team tab waits on.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { bundledPreset } from '../readyAgent/presets';
import { runHex } from './team';
import { forgetRoleStart, forgetRoleStarts, noteRoleStart, ROLE_START_WAIT_MS, rolePreset, roleStartRows, teamStartChoices } from './teamStart';

beforeEach(() => setLanguage('en'));
afterEach(() => forgetRoleStarts());

const run = (byte: number) => new Uint8Array(16).fill(byte);
const agent = (id: string, extra: Partial<AgentTileModel> = {}): AgentTileModel => ({ id, name: id, accent: '', kind: 'claude', machine: 'm1', machineId: id.split('/')[0]!,
  workspace: '', state: 'idle', preview: '', projectId: 'p', firstRunId: runHex(run(1)), runId: run(2), ...extra });
const shared = { projectId: 'p' };

describe('role presets', () => {
  it('are the bundled ready agent with a role and a first message naming it, in the window\'s language', () => {
    const helper = bundledPreset()!;
    const dev = rolePreset('board_keeper')!;
    expect([dev.id, dev.role, dev.bundled, dev.folder, dev.kinds]).toEqual(['role-board-keeper', 'board_keeper', true, 'project', helper.kinds]);
    expect(dev.instruction).toMatch(/^You were started as this project's Board keeper\. Call team_role/);
    setLanguage('tr');
    expect(rolePreset('leader')!.instruction).toMatch(/^Bu projede Lider rolüyle başlatıldınız\./);
    // No usable bundled preset: no role preset either.
    expect(rolePreset('developer', null)).toBeUndefined();
  });

  it('start only in this project\'s folders on connected machines, and a local board only on its machine', () => {
    const projects = [{ node: 'm1', projectId: 'p' }, { node: 'm2', projectId: 'p' }, { node: 'm3', projectId: 'p' }, { node: 'm1', projectId: 'q' }];
    const machines = [{ id: 'm1', online: true }, { id: 'm2', online: true }, { id: 'm3', online: false }, { id: 'm4', online: true }];
    const all = teamStartChoices(projects, machines, shared);
    expect([all.projects.map((p) => p.node), all.machines.map((m) => m.id)]).toEqual([['m1', 'm2'], ['m1', 'm2']]);
    const local = teamStartChoices(projects, machines, { projectId: 'p', writer: { id: 'm2' } });
    expect([local.projects.map((p) => p.node), local.machines.map((m) => m.id)]).toEqual([['m2'], ['m2']]);
    expect(teamStartChoices(projects, machines, { projectId: '' }).projects).toEqual([]);
  });
});

describe('a started agent waits for its role', () => {
  it('is starting, then waiting to connect, then ready for the owner to give the role', () => {
    noteRoleStart('m1/agent-7', shared, 'reviewer', 1000);
    const online = new Set(['m1']);
    const state = (agents: AgentTileModel[], held = new Set<string>(), now = 2000) => roleStartRows(shared, agents, online, held, now).map((r) => r.state);
    expect(state([])).toEqual(['starting']);
    // Listed, but its run is not known yet (or its machine is not connected): its role cannot be given yet.
    expect(state([agent('m1/agent-7', { runId: undefined })])).toEqual(['waiting']);
    expect(roleStartRows(shared, [agent('m1/agent-7')], new Set(), new Set(), 2000).map((r) => r.state)).toEqual(['waiting']);
    const [ready] = roleStartRows(shared, [agent('m1/agent-7')], online, new Set(), 2000);
    expect([ready?.state, ready?.candidate?.identity, ready?.candidate?.run]).toEqual(['ready', { node: 'm1', agent: 'agent-7', firstRun: runHex(run(1)) }, runHex(run(2))]);
    // Once the team holds it, the wait is over; so it is when the agent was closed or the wait ran out.
    expect(state([agent('m1/agent-7')], new Set([JSON.stringify(ready!.candidate!.identity)]))).toEqual([]);
    expect(state([agent('m1/agent-7', { closed: true })])).toEqual([]);
    expect(state([], new Set(), 1000 + ROLE_START_WAIT_MS)).toEqual([]);
  });

  it('belongs to its own board only, and is forgotten on request', () => {
    noteRoleStart('m1/agent-7', { projectId: 'p', writer: { id: 'm1' } }, 'developer', 1000);
    noteRoleStart('m2/agent-8', shared, 'leader', 1000);
    const keys = (board: { projectId: string; writer?: { id: string } }) => roleStartRows(board, [], new Set(), new Set(), 2000).map((r) => r.start.agentKey);
    expect([keys(shared), keys({ projectId: 'p', writer: { id: 'm1' } }), keys({ projectId: 'q' })]).toEqual([['m2/agent-8'], ['m1/agent-7'], []]);
    forgetRoleStart('m2/agent-8');
    expect(keys(shared)).toEqual([]);
  });

  it('folds projectId in teamStartChoices and roleStartRows (F517042)', () => {
    const projects = [
      { node: 'm1', projectId: 'github.com/Acme/Repo.git#main' },
      { node: 'm2', projectId: 'github.com/other/repo#main' },
    ];
    const machines = [{ id: 'm1', online: true }, { id: 'm2', online: true }];
    const board = { projectId: 'github.com/acme/repo#main' };
    const choices = teamStartChoices(projects, machines, board);
    expect(choices.projects.map((p) => p.node)).toEqual(['m1']);
    expect(choices.machines.map((m) => m.id)).toEqual(['m1']);

    noteRoleStart('m1/agent-7', { projectId: 'github.com/Acme/Repo.git#main' }, 'leader', 1000);
    const rows = roleStartRows(board, [agent('m1/agent-7', { projectId: 'github.com/Acme/Repo.git#main' })], new Set(['m1']), new Set(), 2000);
    expect(rows.map((r) => [r.start.agentKey, r.state])).toEqual([['m1/agent-7', 'ready']]);
  });
});
