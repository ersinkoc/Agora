// t-6005 S5b: the window builds exactly the bytes the writer and every node check (the shared vectors), and signs a flow's enable
// statement with a device key that verifies over them.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { toHex, type Device } from './approval';
import { flowEnableMessage, flowStop, signFlowEnable, type FlowBindingFields } from './flowEnable';
import type { TeamRoleName } from './team';

type Binding = { slot: string; role?: string; agent?: { node_id: string; agent_id: string; first_run_hex: string } };
type Vector = {
  case: string; project_id: string; name: string; flow_sha256_hex: string; bindings: Binding[]; include_skip_permissions: boolean;
  team_version: number | string; issued_at_ms: number; expires_at_ms: number; nonce: string; signer_device_id: string; signed_hex: string;
  budget?: { tasks?: number; steps_per_task?: number; checks_per_hour?: number };
};
const vectors = (JSON.parse(readFileSync('../../schema/fixtures/signing/flow-enable-v1.json', 'utf8')
  .replace(/"team_version": (\d+)/g, '"team_version": "$1"')) as { cases: Vector[] }).cases;
const binding = (b: Binding): FlowBindingFields => (b.agent
  ? { slot: b.slot, agent: { node: b.agent.node_id, agent: b.agent.agent_id, firstRun: b.agent.first_run_hex } }
  : { slot: b.slot, role: b.role!.replace('TEAM_ROLE_', '').toLowerCase() as TeamRoleName });

async function device(): Promise<Device> {
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']) as CryptoKeyPair;
  return { id: 'web-0011223344556677', keys } as Device;
}
const enc = new TextEncoder();
const TEXT = enc.encode('format = 1\nname = "f"\n');

describe('a flow\'s enable statement (t-6005 S5b)', () => {
  it('builds every vector byte for byte', () => {
    expect(vectors.length).toBeGreaterThanOrEqual(4);
    for (const c of vectors) {
      const bytes = flowEnableMessage({
        projectId: c.project_id, name: c.name, flowSha256: c.flow_sha256_hex, bindings: c.bindings.map(binding),
        budget: { tasks: c.budget?.tasks ?? 0, stepsPerTask: c.budget?.steps_per_task ?? 0, checksPerHour: c.budget?.checks_per_hour ?? 0 },
        includeSkipPermissions: c.include_skip_permissions, teamVersion: c.team_version, issuedAtMs: c.issued_at_ms,
        expiresAtMs: c.expires_at_ms, nonce: c.nonce, signerDeviceId: c.signer_device_id,
      });
      expect(toHex(bytes), c.case).toBe(c.signed_hex);
    }
  });

  it('signs the next version over the text\'s hash, sorted bindings, with a key that verifies, and encodes as the writer reads it', async () => {
    const d = await device();
    const e = await signFlowEnable(d, {
      projectId: 'github.com/acme/shop', name: 'f', flow: TEXT, hours: 4, includeSkipPermissions: false, heldVersion: '6',
      budget: { tasks: 10, stepsPerTask: 50, checksPerHour: 20 },
      bindings: [{ slot: 'reviewer', role: 'reviewer' }, { slot: 'developer', agent: { node: 'laptop', agent: 'agent-3', firstRun: '0f'.repeat(16) } }],
    }, 1796900000000, '00112233445566778899aabbccddeeff');
    expect(e).toBeDefined();
    const wire = agora.v1.FlowEnable.decode(agora.v1.FlowEnable.encode(e!).finish());
    const s = wire.statement as agora.v1.FlowStatement;
    expect(String(wire.expectedTeamVersion)).toBe('6');
    expect([String(s.teamVersion), String(s.issuedAtMs), String(s.expiresAtMs)]).toEqual(['7', '1796900000000', '1796914400000']);
    expect(s.bindings.map((b) => b.slot)).toEqual(['developer', 'reviewer']);
    expect(toHex(s.flowSha256)).toBe(toHex(new Uint8Array(await crypto.subtle.digest('SHA-256', TEXT))));
    expect(new TextDecoder().decode(s.flow)).toBe('format = 1\nname = "f"\n');
    const bytes = flowEnableMessage({
      projectId: s.projectId, name: s.name, flowSha256: toHex(s.flowSha256),
      bindings: [{ slot: 'developer', agent: { node: 'laptop', agent: 'agent-3', firstRun: '0f'.repeat(16) } }, { slot: 'reviewer', role: 'reviewer' }],
      budget: { tasks: 10, stepsPerTask: 50, checksPerHour: 20 }, includeSkipPermissions: false, teamVersion: 7n, issuedAtMs: 1796900000000,
      expiresAtMs: 1796914400000, nonce: s.nonce, signerDeviceId: d.id,
    });
    expect(s.signature).toHaveLength(64);
    expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, d.keys.publicKey, s.signature as BufferSource, bytes as BufferSource)).toBe(true);
  });

  it('is no statement for what the writer would refuse', async () => {
    const d = await device();
    const base = { projectId: 'p', name: 'f', flow: TEXT, hours: 4, includeSkipPermissions: false, heldVersion: 1,
      budget: { tasks: 10, stepsPerTask: 50, checksPerHour: 20 }, bindings: [] as FlowBindingFields[] };
    expect(await signFlowEnable(d, { ...base, hours: 25 })).toBeUndefined();
    expect(await signFlowEnable(d, { ...base, flow: new Uint8Array() })).toBeUndefined();
    expect(await signFlowEnable(d, { ...base, budget: { ...base.budget, checksPerHour: 121 } })).toBeUndefined();
    expect(await signFlowEnable(d, { ...base, bindings: [{ slot: 'a', role: 'developer' }, { slot: 'a', role: 'reviewer' }] })).toBeUndefined();
    expect(await signFlowEnable(d, { ...base, bindings: [{ slot: 'a', agent: { node: 'n', agent: 'x', firstRun: '' } }] })).toBeUndefined();
  });

  it('stops the flow in force, or one task\'s run', () => {
    expect(toHex(flowStop('p', 'ab'.repeat(32)).flowSha256 as Uint8Array)).toBe('ab'.repeat(32));
    expect(flowStop('p', 'ab'.repeat(32), 't-1').taskId).toBe('t-1');
    expect(() => flowStop('p', 'AB')).toThrow();
  });
});
