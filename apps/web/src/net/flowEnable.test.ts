// t-6005 S5b: the window builds exactly the bytes the writer and every node check (the shared vectors), and signs a flow's enable
// statement with a device key that verifies over them.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { toHex, type Device } from './approval';
import { flowEnableMessage, flowEnableMessageV2, flowStop, signSpecialistFlowEnable, specialistFlowMessage, signFlowEnable, type FlowBindingFields } from './flowEnable';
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

describe('several flows per project: the v2 bytes (ADR-0169 Amendment D, t-11088)', () => {
  const v2 = (JSON.parse(readFileSync('../../schema/fixtures/signing/flow-enable-v2.json', 'utf8')
    .replace(/"team_version": (\d+)/g, '"team_version": "$1"')) as { cases: (Vector & { replaces_flow_sha256_hex: string })[] }).cases;
  const fields = (c: Vector) => ({
    projectId: c.project_id, name: c.name, flowSha256: c.flow_sha256_hex, bindings: c.bindings.map(binding),
    budget: { tasks: c.budget?.tasks ?? 0, stepsPerTask: c.budget?.steps_per_task ?? 0, checksPerHour: c.budget?.checks_per_hour ?? 0 },
    includeSkipPermissions: c.include_skip_permissions, teamVersion: c.team_version, issuedAtMs: c.issued_at_ms,
    expiresAtMs: c.expires_at_ms, nonce: c.nonce, signerDeviceId: c.signer_device_id,
  });

  it('builds every vector byte for byte, adding beside and replacing', () => {
    expect(v2.length).toBeGreaterThanOrEqual(4);
    expect(v2.some((c) => c.replaces_flow_sha256_hex === '')).toBe(true);
    expect(v2.some((c) => c.replaces_flow_sha256_hex.length === 64)).toBe(true);
    for (const c of v2) expect(toHex(flowEnableMessageV2(fields(c), c.replaces_flow_sha256_hex)), c.case).toBe(c.signed_hex);
  });

  it('never signs the v1 bytes, and refuses a replaced hash that is not 64 lowercase hex characters', () => {
    const c = v2[1]!;
    expect(toHex(flowEnableMessageV2(fields(c), ''))).not.toBe(toHex(flowEnableMessageV2(fields(c), c.replaces_flow_sha256_hex)));
    expect(toHex(flowEnableMessage(fields(c)))).not.toBe(c.signed_hex);
    for (const bad of ['ab', c.replaces_flow_sha256_hex.toUpperCase(), `${c.replaces_flow_sha256_hex}00`]) {
      expect(() => flowEnableMessageV2(fields(c), bad)).toThrow(RangeError);
    }
  });
});

describe('several flows per project: the signed choice (ADR-0169 Amendment D, t-11088 c3)', () => {
  const base = { projectId: 'p', name: 'f', flow: TEXT, hours: 4, includeSkipPermissions: false, heldVersion: 6,
    budget: { tasks: 10, stepsPerTask: 50, checksPerHour: 20 }, bindings: [] as FlowBindingFields[] };
  const verifies = async (d: Device, s: agora.v1.FlowStatement, bytes: Uint8Array) =>
    crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, d.keys.publicKey, s.signature as BufferSource, bytes as BufferSource);
  const fieldsOf = (s: agora.v1.FlowStatement, d: Device) => ({ projectId: s.projectId, name: s.name, flowSha256: toHex(s.flowSha256), bindings: [],
    budget: base.budget, includeSkipPermissions: false, teamVersion: 7n, issuedAtMs: 1000, expiresAtMs: 1000 + 4 * 3_600_000, nonce: s.nonce, signerDeviceId: d.id });

  it('signs an addition and a replacement under v2, the replaced hash on the wire; none of it under v1', async () => {
    const d = await device();
    const add = agora.v1.FlowEnable.decode(agora.v1.FlowEnable.encode((await signFlowEnable(d, { ...base, replaces: '' }, 1000, 'a'.repeat(32)))!).finish());
    const s = add.statement as agora.v1.FlowStatement;
    expect(s.replacesFlowSha256).toHaveLength(0);
    expect(await verifies(d, s, flowEnableMessageV2(fieldsOf(s, d), ''))).toBe(true);
    expect(await verifies(d, s, flowEnableMessage(fieldsOf(s, d)))).toBe(false);
    const sha = 'cd'.repeat(32);
    const put = agora.v1.FlowEnable.decode(agora.v1.FlowEnable.encode((await signFlowEnable(d, { ...base, replaces: sha }, 1000, 'a'.repeat(32)))!).finish());
    const r = put.statement as agora.v1.FlowStatement;
    expect(toHex(r.replacesFlowSha256)).toBe(sha);
    expect(await verifies(d, r, flowEnableMessageV2(fieldsOf(r, d), sha))).toBe(true);
    expect(await verifies(d, r, flowEnableMessageV2(fieldsOf(r, d), ''))).toBe(false);
    // Without the choice, today's statement: v1, which replaces every flow.
    const all = (await signFlowEnable(d, base, 1000, 'a'.repeat(32)))!.statement as agora.v1.FlowStatement;
    expect(await verifies(d, all, flowEnableMessage(fieldsOf(all, d)))).toBe(true);
  });

  it('is no statement for a malformed replaced hash, nor for a pinned enable with a choice', async () => {
    const d = await device();
    for (const bad of ['CD'.repeat(32), 'cd'.repeat(31), 'zz'.repeat(32)]) expect(await signFlowEnable(d, { ...base, replaces: bad })).toBeUndefined();
    const agent = { node: 'n', agent: 'a', firstRun: '01'.repeat(16) };
    const pinned = { ...base, bindings: [{ slot: 'design', agent }], pins: [{ slot: 'design', id: '2', revision: '4', run: '03'.repeat(16) }] };
    expect(await signSpecialistFlowEnable(d, { ...pinned, replaces: '' }, 1000, 'a'.repeat(32))).toBeUndefined();
    expect(await signSpecialistFlowEnable(d, pinned, 1000, 'a'.repeat(32))).toBeDefined();
  });
});

describe('a specialist flow (ADR-0185)', () => {
  const agent = { node: 'n', agent: 'a', firstRun: '01'.repeat(16) };
  const pin = { slot: 'design', id: '2', revision: '4', run: '03'.repeat(16) };
  const r = {
    projectId: 'p', name: 'test', flow: TEXT, hours: 1, includeSkipPermissions: false, heldVersion: '6',
    budget: { tasks: 0, stepsPerTask: 0, checksPerHour: 0 }, bindings: [{ slot: pin.slot, agent }], pins: [pin],
  };

  it('matches the Rust pinned() signing vector byte for byte', () => {
    const bytes = specialistFlowMessage({ ...r, flowSha256: '01'.repeat(32), teamVersion: '7',
      issuedAtMs: 1000, expiresAtMs: 3000, nonce: 'a'.repeat(32), signerDeviceId: 'device' }, [pin]);
    expect(toHex(bytes)).toBe(readFileSync('../../crates/agora-protocol/tests/specialist-enable.hex', 'utf8').trim());
  });

  it('signs the specialist domain only and preserves exact revisions and both run identities through command 231', async () => {
    const d = await device();
    const version = '9007199254740993';
    const pins = [{ ...pin, slot: 'write', revision: version }, pin];
    const bindings = [...r.bindings, { slot: 'write', agent: { ...agent, agent: 'b' } }];
    const e = await signSpecialistFlowEnable(d, { ...r, heldVersion: version, pins, bindings }, 1000, 'a'.repeat(32));
    expect(e).toBeDefined();
    const command = agora.v1.CommandRequest;
    const wire = command.decode(command.encode({ specialistFlowEnable: e! }).finish()).specialistFlowEnable!;
    expect(String(wire.expectedTeamVersion)).toBe(version);
    expect(wire.pins!.map(p => p.slot)).toEqual(['design', 'write']);
    expect(String(wire.pins![1]!.role!.revision)).toBe(version);
    expect(toHex(wire.pins![0]!.runId!)).toBe(pin.run);
    const s = wire.statement!;
    expect(toHex(s.bindings![0]!.agent!.firstRunId!)).toBe(agent.firstRun);
    const fields = { ...r, bindings, teamVersion: String(s.teamVersion), flowSha256: toHex(s.flowSha256!),
      issuedAtMs: 1000, expiresAtMs: 3601000, nonce: 'a'.repeat(32), signerDeviceId: d.id };
    const verify = (bytes: Uint8Array) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' },
      d.keys.publicKey, s.signature as BufferSource, bytes as BufferSource);
    const sorted = [...pins].reverse();
    expect(await verify(specialistFlowMessage(fields, sorted))).toBe(true);
    expect(await verify(flowEnableMessage(fields))).toBe(false);
    for (const change of [{ id: '1' }, { revision: '5' }, { run: '04'.repeat(16) }]) {
      expect(await verify(specialistFlowMessage(fields, [{ ...pin, ...change }, sorted[1]!]))).toBe(false);
    }
  });

  it('keeps the confirmation intact while hashing and signing', async () => {
    const d = await device();
    const draft = { ...r, flow: TEXT.slice(), pins: [{ ...pin }], bindings: [{ slot: pin.slot, agent: { ...agent } }], budget: { ...r.budget } };
    const pending = signSpecialistFlowEnable(d, draft);
    draft.flow.fill(0);
    draft.pins[0]!.run = '05'.repeat(16);
    draft.bindings[0]!.agent.agent = 'changed';
    draft.budget.tasks = 99;
    const enabled = await pending;
    expect(enabled?.statement?.flow).toEqual(TEXT);
    expect(enabled?.statement?.bindings?.[0]?.agent?.agentId).toBe(agent.agent);
    expect(enabled?.statement?.budget?.tasks).toBe(0);
    expect(toHex(enabled!.pins![0]!.runId!)).toBe(pin.run);
  });

  it('refuses empty, repeated, unmatched or malformed pins and role-only bindings', async () => {
    const d = await device();
    for (const pins of [[], [pin, pin], ...[{ slot: 'other' }, { id: '0' }, { id: '5' }, { revision: '7' },
      { id: '02' }, { revision: '4.5' }, { run: 'abcd' }, { run: 'FF'.repeat(16) }].map(p => [{ ...pin, ...p }])]) {
      expect(await signSpecialistFlowEnable(d, { ...r, pins })).toBeUndefined();
    }
    expect(await signSpecialistFlowEnable(d, { ...r, bindings: [{ slot: pin.slot, role: 'developer' }] })).toBeUndefined();
  });
});
