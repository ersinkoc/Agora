// ADR-0156 slice 1 (t-2286): the window builds exactly the bytes the hub and the node check (the shared vectors), and signs a quota group
// or a project's quota settings with a device key that verifies.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { toHex, type Device } from './approval';
import {
  freshNonce, groupClearMessage, groupSetMessage, isGroupName, isRoute, projectMessage, routesOf, signGroupClear, signGroupSet,
  signProjectSettings,
} from './quotaShare';

type Vector = {
  name: string; action: 'group-set' | 'group-clear' | 'project'; signed_hex: string; signed_at_ms: number; nonce: string;
  node_id?: string; kind?: string; account?: string; group?: string; project_id?: string; share?: boolean; routes?: string[];
};
const doc = JSON.parse(readFileSync('../../schema/fixtures/signing/quota-share-v1.json', 'utf8')) as { cases: Vector[] };

const bytesOf = (c: Vector) => (c.action === 'group-set'
  ? groupSetMessage(c.node_id ?? '', c.kind ?? '', c.account ?? '', c.group ?? '', c.signed_at_ms, c.nonce)
  : c.action === 'group-clear'
    ? groupClearMessage(c.node_id ?? '', c.kind ?? '', c.account ?? '', c.signed_at_ms, c.nonce)
    : projectMessage(c.project_id ?? '', c.share ?? false, c.routes ?? [], c.signed_at_ms, c.nonce));

async function device(): Promise<Device> {
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']) as CryptoKeyPair;
  return { id: 'web-0011223344556677', keys } as Device;
}
const verifies = (d: Device, signature: unknown, message: Uint8Array) =>
  crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, d.keys.publicKey, signature as BufferSource, message as BufferSource);

describe('quota share signing', () => {
  it('builds every vector byte for byte, for each of the three actions', () => {
    expect(new Set(doc.cases.map((c) => c.action))).toEqual(new Set(['group-set', 'group-clear', 'project']));
    for (const c of doc.cases) expect(toHex(bytesOf(c)), c.name).toBe(c.signed_hex);
  });

  it('signs a group, its end and a project with a key that verifies over those bytes', async () => {
    const d = await device();
    const target = { nodeId: 'laptop', kind: 'claude-code', account: '' };
    const set = await signGroupSet(d, target, 'team-max', 5, 'n1');
    expect(set).toMatchObject({ kind: 'claude-code', account: '', group: 'team-max', signedAtMs: 5, nonce: 'n1', signerDeviceId: d.id });
    expect(await verifies(d, set?.signature, groupSetMessage('laptop', 'claude-code', '', 'team-max', 5, 'n1'))).toBe(true);
    // Signed for another machine, it is another message: a hub cannot move it.
    expect(await verifies(d, set?.signature, groupSetMessage('other', 'claude-code', '', 'team-max', 5, 'n1'))).toBe(false);
    const clear = await signGroupClear(d, target, 6, 'n2');
    expect(await verifies(d, clear.signature, groupClearMessage('laptop', 'claude-code', '', 6, 'n2'))).toBe(true);
    const project = await signProjectSettings(d, 'p1', true, ['team-max', 'build-box/codex', 'solo', 'team-max'], 7, 'n3');
    expect(project?.routes).toEqual(['build-box/codex', 'solo', 'team-max']);
    expect(await verifies(d, project?.signature, projectMessage('p1', true, ['build-box/codex', 'solo', 'team-max'], 7, 'n3'))).toBe(true);
  });

  it('refuses a group or a route an email or a display name could be typed into, and signs nothing then', async () => {
    for (const ok of ['team-max', 'solo', 'a', '0-9', 'a'.repeat(64)]) expect(isGroupName(ok), ok).toBe(true);
    for (const bad of ['', 'Team', 'me@example.org', 'two words', 'dot.name', 'under_score', 'ç', 'a'.repeat(65)]) expect(isGroupName(bad), bad).toBe(false);
    expect(isRoute('build-box/codex')).toBe(true);
    expect(isRoute('Build.Box_1/claude-code')).toBe(true);
    for (const bad of ['/codex', 'box/', 'a/b/c', 'box/Codex', 'two words/codex', 'Me@x', 'hub/codex', 'box/-x', `${'a'.repeat(65)}/codex`]) expect(isRoute(bad), bad).toBe(false);
    expect(routesOf(Array.from({ length: 65 }, (_, i) => `g${i}`))).toBeUndefined();
    expect(routesOf(['b', 'a', 'b'])).toEqual(['a', 'b']);
    expect(routesOf(['ok', 'not ok'])).toBeUndefined();
    const d = await device();
    expect(await signGroupSet(d, { nodeId: 'laptop', kind: 'claude-code', account: '' }, 'Me@example.org', 1)).toBeUndefined();
    expect(await signProjectSettings(d, 'p', true, ['Team'], 1)).toBeUndefined();
  });

  it('refuses a signing time that would not read back as the same whole number', () => {
    for (const bad of [1.5, -1, 2 ** 53, Number.NaN]) expect(() => groupClearMessage('n', 'k', '', bad, 'x'), String(bad)).toThrow(RangeError);
  });

  it('makes a fresh 32-character lowercase hex nonce each time', () => {
    const a = freshNonce(), b = freshNonce();
    expect(a).toMatch(/^[0-9a-f]{32}$/);
    expect(a).not.toBe(b);
  });
});
