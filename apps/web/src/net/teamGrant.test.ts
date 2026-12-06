// ADR-0155 slice 2 (t-2128): the window builds exactly the bytes the writer and the receiving node check (the shared vectors, the
// ADR-0156 `move_on_quota` file too), and signs the leader's grant with a device key that verifies.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { toHex, type Device } from './approval';
import { actionsOf, DEFAULT_GRANT_ACTIONS, endGrant, grantMessage, signGrant, type GrantAction } from './teamGrant';

type Vector = {
  name: string; project_id: string; leader_node_id: string; leader_agent_id: string; first_run_hex: string; bound_run_hex: string;
  team_version: number | string; actions: GrantAction[]; include_skip_permissions: boolean; issued_at_ms: number; expires_at_ms: number;
  nonce: string; signer_device_id: string; signed_hex: string;
};
// JSON.parse would round 2^64 - 1: read the team version as text.
const cases = (file: string) => (JSON.parse(readFileSync(`../../schema/fixtures/signing/${file}`, 'utf8')
  .replace(/"team_version": (\d+)/g, '"team_version": "$1"')) as { cases: Vector[] }).cases;

async function device(): Promise<Device> {
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']) as CryptoKeyPair;
  return { id: 'web-0011223344556677', keys } as Device;
}

const hex = (b: number) => b.toString(16).padStart(2, '0').repeat(16);
const request = {
  projectId: 'github.com/acme/shop', leader: { node: 'laptop', agent: 'agent-1', firstRun: hex(1) }, boundRun: hex(0xa1),
  heldVersion: '6', actions: ['give', 'create'], hours: 4, includeSkipPermissions: false,
};

describe('the leader\'s grant', () => {
  it('builds every vector byte for byte, the move_on_quota one too', () => {
    const all = [...cases('team-grant-v1.json'), ...cases('team-grant-v1-move-on-quota.json')];
    expect(all.length).toBeGreaterThan(3);
    for (const c of all) {
      const bytes = grantMessage({
        projectId: c.project_id, leader: { node: c.leader_node_id, agent: c.leader_agent_id, firstRun: c.first_run_hex },
        boundRun: c.bound_run_hex, teamVersion: c.team_version, actions: c.actions, includeSkipPermissions: c.include_skip_permissions,
        issuedAtMs: c.issued_at_ms, expiresAtMs: c.expires_at_ms, nonce: c.nonce, signerDeviceId: c.signer_device_id,
      });
      expect(toHex(bytes), c.name).toBe(c.signed_hex);
    }
  });

  it('carries known actions only, sorted, without repeats, at least one', () => {
    expect(actionsOf(['give', 'create', 'give'])).toEqual(['create', 'give']);
    expect(actionsOf(['take_back_stale', 'move_on_quota', 'create'])).toEqual(['create', 'move_on_quota', 'take_back_stale']);
    expect(actionsOf([])).toBeUndefined();
    expect(actionsOf(['give', 'approve'])).toBeUndefined();
    expect(DEFAULT_GRANT_ACTIONS).toEqual(['create', 'give']);
  });

  it('signs the next version\'s grant with a key that verifies over its bytes, and encodes as the writer reads it', async () => {
    const d = await device();
    const set = await signGrant(d, request, 1796480000000, '00112233445566778899aabbccddeeff');
    expect(set).toBeDefined();
    // Encoded and read back as the writer would: the next version, four hours, the sorted actions.
    const wire = agora.v1.TeamGrantSet.decode(agora.v1.TeamGrantSet.encode(set!).finish());
    const g = wire.grant!;
    expect(wire.expectedTeamVersion.toString()).toBe('6');
    expect([String(g.teamVersion), String(g.issuedAtMs), String(g.expiresAtMs)]).toEqual(['7', '1796480000000', '1796494400000']);
    expect([g.actions, g.includeSkipPermissions, g.signerDeviceId, g.leader?.agentId]).toEqual([['create', 'give'], false, d.id, 'agent-1']);
    // The bytes are the first vector's (same fields): the signature verifies over them.
    const first = cases('team-grant-v1.json')[0]!;
    const message = Uint8Array.from(first.signed_hex.match(/../g)!, (b) => parseInt(b, 16));
    expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, d.keys.publicKey, g.signature as BufferSource, message as BufferSource))
      .toBe(true);
  });

  it('keeps a version above 2^53 exact', async () => {
    const set = await signGrant(await device(), { ...request, heldVersion: '9007199254740993' }, 5, 'n');
    const g = agora.v1.TeamGrantSet.decode(agora.v1.TeamGrantSet.encode(set!).finish()).grant!;
    expect(String(g.teamVersion)).toBe('9007199254740994');
  });

  it('signs nothing for a grant the writer would refuse', async () => {
    const d = await device();
    for (const bad of [{ hours: 0 }, { hours: 25 }, { hours: 1.5 }, { actions: [] }, { actions: ['approve'] }, { boundRun: '' },
      { heldVersion: '18446744073709551615' }, { heldVersion: 'x' }, { heldVersion: '-1' }]) {
      expect(await signGrant(d, { ...request, ...bad }, 5, 'n'), JSON.stringify(bad)).toBeUndefined();
    }
    const longest = agora.v1.TeamGrantSet.decode(agora.v1.TeamGrantSet.encode((await signGrant(d, { ...request, hours: 24 }, 5, 'n'))!).finish());
    expect(String(longest.grant?.expiresAtMs)).toBe(String(5 + 24 * 3_600_000));
  });

  it('ends the grant unsigned, at the held version', () => {
    const end = agora.v1.TeamGrantSet.decode(agora.v1.TeamGrantSet.encode(endGrant('p', '12')).finish());
    expect([end.projectId, end.expectedTeamVersion.toString(), end.end, end.grant]).toEqual(['p', '12', true, null]);
  });
});
