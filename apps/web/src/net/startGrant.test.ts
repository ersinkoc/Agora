// ADR-0170 (t-5861 step 4): the window builds exactly the bytes the machine checks (the shared vectors) and signs the owner's permission
// for agents to start agents with a device key that verifies, its lists sorted as the machine requires.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { toHex, type Device } from './approval';
import { problemOf, signStartGrant, sortedUnique, startGrantMessage, type StartGrantRequest } from './startGrant';

type Vector = {
  name: string; node_id: string; project_id: string; grant_id: string; who: string[]; kinds: string[]; folders: string[];
  skip_permissions: boolean; max_running: number; starts_per_hour: number; quota_percent: number; issued_at_ms: number;
  expires_at_ms: number; signer_device_id: string; signed_hex: string;
};
const cases = (JSON.parse(readFileSync('../../schema/fixtures/signing/start-grant-v1.json', 'utf8')) as { cases: Vector[] }).cases;

async function device(): Promise<Device> {
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']) as CryptoKeyPair;
  return { id: 'web-0011223344556677', keys } as Device;
}

const request: StartGrantRequest = {
  nodeId: 'blackview', projectId: 'github.com/acme/shop', who: ['leader', 'any'], kinds: ['codex', 'claude-code'],
  folders: ['/home/me/shop'], skipPermissions: true, maxRunning: 6, startsPerHour: 20, quotaPercent: 80, days: 7,
};

describe('the permission for agents to start agents', () => {
  it('builds every vector byte for byte', () => {
    expect(cases.length).toBeGreaterThanOrEqual(4);
    for (const c of cases) {
      const bytes = startGrantMessage({
        nodeId: c.node_id, projectId: c.project_id, grantId: c.grant_id, who: c.who, kinds: c.kinds, folders: c.folders,
        skipPermissions: c.skip_permissions, maxRunning: c.max_running, startsPerHour: c.starts_per_hour, quotaPercent: c.quota_percent,
        issuedAtMs: c.issued_at_ms, expiresAtMs: c.expires_at_ms, signerDeviceId: c.signer_device_id,
      });
      expect(toHex(bytes), c.name).toBe(c.signed_hex);
    }
  });

  it('sorts its lists by their bytes, without repeats', () => {
    expect(sortedUnique(['leader', 'any', 'any'])).toEqual(['any', 'leader']);
    expect(sortedUnique(['codex', 'claude-code'])).toEqual(['claude-code', 'codex']);
    // Bytes, not the locale: an upper-case letter sorts before every lower-case one, a multi-byte letter after them.
    expect(sortedUnique(['/b', '/Z', '/ç', '/a'])).toEqual(['/Z', '/a', '/b', '/ç']);
  });

  it('says what keeps a request from being signed', () => {
    expect(problemOf(request)).toBeUndefined();
    expect(problemOf({ ...request, who: [] })).toBe('who');
    expect(problemOf({ ...request, kinds: [] })).toBe('kinds');
    expect(problemOf({ ...request, kinds: ['Codex'] })).toBe('kinds');
    expect(problemOf({ ...request, folders: [] })).toBe('folders');
    expect(problemOf({ ...request, folders: ['/a\nb'] })).toBe('folders');
    expect(problemOf({ ...request, maxRunning: 0 })).toBe('limits');
    expect(problemOf({ ...request, startsPerHour: 361 })).toBe('limits');
    expect(problemOf({ ...request, quotaPercent: 101 })).toBe('limits');
    expect(problemOf({ ...request, days: 31 })).toBe('days');
    expect(problemOf({ ...request, days: 30 })).toBeUndefined();
  });

  it('signs a permission the machine can verify, with its lists sorted and its end in days', async () => {
    const d = await device();
    const now = 1_796_900_000_000;
    const set = await signStartGrant(d, request, now, '00112233445566778899aabbccddeeff');
    expect(set).toBeDefined();
    const wire = agora.v1.StartGrantSet.decode(agora.v1.StartGrantSet.encode(set!).finish());
    const g = wire.grant as agora.v1.StartGrant;
    expect(g.who).toEqual(['any', 'leader']);
    expect(g.kinds).toEqual(['claude-code', 'codex']);
    expect(String(g.expiresAtMs)).toBe(String(now + 7 * 86_400_000));
    expect(g.signature.length).toBe(64);
    const message = startGrantMessage({
      nodeId: g.nodeId, projectId: g.projectId, grantId: g.grantId, who: g.who, kinds: g.kinds, folders: g.folders,
      skipPermissions: g.skipPermissions, maxRunning: g.maxRunning, startsPerHour: g.startsPerHour, quotaPercent: g.quotaPercent,
      issuedAtMs: Number(g.issuedAtMs), expiresAtMs: Number(g.expiresAtMs), signerDeviceId: g.signerDeviceId,
    });
    // The first vector is this very request, signed at the same time with the same id: the bytes are the machine's.
    expect(toHex(message)).toBe(cases[0]!.signed_hex);
    const ok = await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, d.keys.publicKey, g.signature as BufferSource,
      message as BufferSource);
    expect(ok).toBe(true);
    expect(await signStartGrant(d, { ...request, days: 0 }, now)).toBeUndefined();
  });
});
