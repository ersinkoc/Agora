// t-2128 (ADR-0155 slice 2 supplement): the owner's window holds the leader's permission as the writer states it (ProjectTeam.grant,
// TeamChanged.grant / grant_ended), keeps it across later changes, and drops it at an end, a new leader, or a missed change.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { applyTeamChanged, runHex, teamKey, teamOf, type TeamMemberV, type TeamV } from './team';
import { permissionState } from './teamGrant';

const bin = (name: string) => readFileSync(`../../schema/fixtures/team-grant-supplement/${name}.bin`);
const hex = (b: number) => b.toString(16).padStart(2, '0').repeat(16);
const leader = { node: 'laptop', agent: 'agent-1', firstRun: hex(1) };
const key = teamKey('github.com/acme/shop', 'laptop');
const held = (version: string, extra: Partial<TeamV> = {}): Map<string, TeamV> => new Map([[key, {
  projectId: 'github.com/acme/shop', writer: 'laptop', version, members: [{ identity: leader, role: 'leader', boundRun: hex(0xa1) }], ...extra,
}]]);
const issued = () => agora.v1.TeamChanged.decode(bin('agora.v1.TeamChanged.grant_issued'));
const grant = { leader, boundRun: hex(0xa1), actions: ['create', 'give'], includeSkipPermissions: false, issuedAtMs: 1796480000000, expiresAtMs: 1796494400000, signerDeviceId: 'web-0011223344556677' };

describe('the leader\'s permission the window holds', () => {
  it('reads it from the team in a snapshot', () => {
    const team = teamOf(agora.v1.ProjectTeam.decode(bin('agora.v1.ProjectTeam.with_grant')));
    expect(team?.grant).toEqual(grant);
  });

  it('takes it from the change that issues it, keeps it at later changes, and drops it at its end', () => {
    const teams = held('6');
    expect(applyTeamChanged(teams, 'hub', issued())).toBe(true);
    expect(teams.get(key)?.grant).toEqual(grant);
    // A later change that says nothing of the permission keeps it.
    const developer = { agent: { nodeId: 'laptop', agentId: 'agent-2', firstRunId: new Uint8Array(16).fill(2) }, role: agora.v1.TeamRole.TEAM_ROLE_DEVELOPER };
    expect(applyTeamChanged(teams, 'laptop', { projectId: 'github.com/acme/shop', localBoardNodeId: 'laptop', teamVersion: 8, upserted: [developer] })).toBe(true);
    expect(teams.get(key)?.grant).toEqual(grant);
    const ended = agora.v1.TeamChanged.decode(bin('agora.v1.TeamChanged.grant_ended'));
    ended.teamVersion = 9 as unknown as typeof ended.teamVersion;
    expect(applyTeamChanged(teams, 'hub', ended)).toBe(true);
    expect(teams.get(key)?.grant).toBeUndefined();
    expect(teams.get(key)?.members.map((m) => m.identity.agent)).toEqual(['agent-1', 'agent-2']);
  });

  it('drops it when the project gets another leader or the window missed a change', () => {
    const teams = held('7', { grant });
    const other = { agent: { nodeId: 'laptop', agentId: 'agent-5', firstRunId: new Uint8Array(16).fill(5) }, role: agora.v1.TeamRole.TEAM_ROLE_LEADER,
      boundRunId: new Uint8Array(16).fill(0xa5) };
    applyTeamChanged(teams, 'hub', { projectId: 'github.com/acme/shop', localBoardNodeId: 'laptop', teamVersion: 8, upserted: [other],
      removed: [{ nodeId: 'laptop', agentId: 'agent-1', firstRunId: new Uint8Array(16).fill(1) }] });
    expect(teams.get(key)?.grant).toBeUndefined();
    const missed = held('7', { grant });
    applyTeamChanged(missed, 'hub', { projectId: 'github.com/acme/shop', localBoardNodeId: 'laptop', teamVersion: 9 });
    expect(missed.get(key)).toMatchObject({ stale: true, members: [] });
    expect(missed.get(key)?.grant).toBeUndefined();
  });

  it('takes the permission in force from the hub\'s whole restatement, and none when it names none', () => {
    const teams = held('6', { grant });
    const full = issued();
    full.full = true;
    full.upserted = [{ agent: { nodeId: 'laptop', agentId: 'agent-1', firstRunId: new Uint8Array(16).fill(1) }, role: agora.v1.TeamRole.TEAM_ROLE_LEADER,
      boundRunId: new Uint8Array(16).fill(0xa1) }];
    applyTeamChanged(teams, 'hub', full);
    expect(teams.get(key)?.grant).toEqual(grant);
    full.grant = null;
    full.teamVersion = 8 as unknown as typeof full.teamVersion;
    applyTeamChanged(teams, 'hub', full);
    expect(teams.get(key)?.grant).toBeUndefined();
  });

  it('keeps no permission that names someone other than the leader, or no end', () => {
    const w = agora.v1.ProjectTeam.decode(bin('agora.v1.ProjectTeam.with_grant'));
    w.grant!.leader!.agentId = 'agent-9';
    expect(teamOf(w)?.grant).toBeUndefined();
    const v = agora.v1.ProjectTeam.decode(bin('agora.v1.ProjectTeam.with_grant'));
    v.grant!.expiresAtMs = 0 as unknown as NonNullable<typeof v.grant>['expiresAtMs'];
    expect(teamOf(v)?.grant).toBeUndefined();
  });
});

describe('how the permission stands for the owner', () => {
  const member: TeamMemberV = { identity: leader, role: 'leader', boundRun: hex(0xa1) };
  it('is none, in force, expired, or for an earlier run', () => {
    expect(permissionState(undefined, member, 0)).toBe('none');
    expect(permissionState(grant, undefined, 0)).toBe('none');
    expect(permissionState(grant, member, grant.expiresAtMs - 1)).toBe('in-force');
    expect(permissionState(grant, member, grant.expiresAtMs)).toBe('expired');
    expect(permissionState(grant, { ...member, boundRun: hex(0xb2) }, 0)).toBe('other-run');
    expect(runHex(new Uint8Array(16).fill(0xa1))).toBe(hex(0xa1));
  });
});
