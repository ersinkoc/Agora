// @vitest-environment jsdom
// t-2128 follow-up ("The window shows a leader's permission a machine kept out"): a machine keeps a leader's permission only when it
// trusts the device that signed it (S7b, `Grants::team_grant_vouched`); the window knows whom each machine trusts (ADR-0061
// `NodeTrustedDevices`) and which device signed the permission, so the Team tab names the project's machines that keep it out.
import { TeamContext, type TeamSource } from './teamSource';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { runHex, teamKey, teamOf, type TeamV } from '../net/team';
import type { BoardModel } from '../net/view';
import { ProjectTeam } from './ProjectTeam';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const run = (byte: number) => new Uint8Array(16).fill(byte);
const hex = (byte: number) => runHex(run(byte))!;
const NOW = Date.now();
const board: BoardModel = { projectId: 'p', project: 'proj', machineIds: ['m1', 'm2', 'm3'], folders: [{ nodeId: 'm1', machine: 'laptop', path: '/p' }, { nodeId: 'm2', machine: 'desk', path: '/p' }], tasks: [], leases: [] };
const leader: AgentTileModel = { id: 'm1/agent-1', name: 'agent-1 name', accent: '#888', kind: 'claude', machine: 'laptop', machineId: 'm1', workspace: '', state: 'idle', preview: '', projectId: 'p', firstRunId: hex(1), runId: run(11) };
const team = (signer: string): TeamV => ({ projectId: 'p', writer: '', version: '5', members: [
  { identity: { node: 'm1', agent: 'agent-1', firstRun: hex(1) }, role: 'leader', boundRun: hex(11) },
], grant: { leader: { node: 'm1', agent: 'agent-1', firstRun: hex(1) }, boundRun: hex(11), actions: ['create', 'give'], includeSkipPermissions: false, issuedAtMs: NOW - 60_000, expiresAtMs: NOW + 3_600_000, signerDeviceId: signer } });
const machines = [{ id: 'm1', name: 'laptop' }, { id: 'm2', name: 'desk' }, { id: 'm3', name: 'build' }];

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const show = (held: TeamV, trusted?: ReadonlyMap<string, readonly string[]>) => {
  const source: TeamSource = { teams: new Map([[teamKey('p', ''), held]]), agents: [leader], online: new Set(['m1', 'm2']), speaks: () => true,
    send: async () => {}, grants: { offered: () => true, sign: async () => undefined }, ...(trusted ? { trusted } : {}) };
  act(() => root.render(<TeamContext.Provider value={source}><ProjectTeam board={board} machines={machines} /></TeamContext.Provider>));
};
const keptOut = () => host.querySelector('[data-team-permission-kept-out]');

describe("the leader's permission on machines that do not trust its signer", () => {
  it('names the project\'s machines that keep it out; a machine that has not said whom it trusts is not named', () => {
    show(team('d1'), new Map([['m1', ['d1']], ['m2', ['d2']]]));
    expect(host.querySelector('[data-team-permission="in-force"]')).not.toBeNull();
    expect(keptOut()?.textContent).toBe('Not in force on desk: it does not trust the device that gave it.');
  });

  it('names only the project\'s machines (its folders and its team), not every machine of the fleet', () => {
    show(team('d1'), new Map([['m1', ['d1']], ['m2', ['d1']], ['m3', ['d2']]]));
    expect(keptOut()).toBeNull();
  });

  it('says nothing more when every machine that said trusts the signer, or nothing is known', () => {
    show(team('d1'), new Map([['m1', ['d1']], ['m2', ['d1', 'd2']]]));
    expect(keptOut()).toBeNull();
    show(team('d1'));
    expect(keptOut()).toBeNull();
  });

  it('carries the signer from the writer\'s statement', () => {
    const v = teamOf({ projectId: 'p', teamVersion: 5, members: [{ agent: { nodeId: 'm1', agentId: 'agent-1', firstRunId: run(1) }, role: agora.v1.TeamRole.TEAM_ROLE_LEADER, boundRunId: run(11) }],
      grant: { leader: { nodeId: 'm1', agentId: 'agent-1', firstRunId: run(1) }, boundRunId: run(11), actions: ['give'], issuedAtMs: NOW, expiresAtMs: NOW + 60_000, signerDeviceId: 'd1' } } as never);
    expect(v?.grant?.signerDeviceId).toBe('d1');
  });
});
