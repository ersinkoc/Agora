// ADR-0067 Amendment A3 (t-6760 step 4): the window signs the same bytes as the machine and says each refusal in words.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { toHex } from './approval';
import { REMOTE_ACCESS_DECISION_MS, remoteAccessErrorKey, remoteAccessMessage, signRemoteAccess } from './remoteAccess';

interface Case { name: string; node_id: string; operation: 'tailscale-on' | 'off'; port: number; expires_at_ms: number; nonce: string; signed_hex: string }
const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/remote-access-v1.json', 'utf8')) as { cases: Case[] };

describe('a signed turn on or off of Tailscale access', () => {
  it('signs the same bytes as the machine (remote-access-v1 vectors)', () => {
    expect(vectors.cases.length).toBeGreaterThan(2);
    for (const c of vectors.cases) expect(toHex(remoteAccessMessage(c.node_id, c.operation, c.port, c.expires_at_ms, c.nonce)), c.name).toBe(c.signed_hex);
  });
  it('signs for that machine and that operation, valid for a short while, with a fresh 16-byte nonce', async () => {
    const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
    const device = { id: 'browser', keys, publicKeyHex: '' };
    const r = await signRemoteAccess(device, 'laptop', true, 1_000);
    expect(r.expiresAtMs).toBe(1_000 + REMOTE_ACCESS_DECISION_MS);
    expect(REMOTE_ACCESS_DECISION_MS).toBeLessThanOrEqual(5 * 60_000);
    expect((r.nonce as Uint8Array).length).toBe(16);
    expect(r.port).toBe(0);
    expect(r.signerDeviceId).toBe('browser');
    const hex = toHex(r.nonce as Uint8Array);
    const verify = (op: 'tailscale-on' | 'off', node: string) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, keys.publicKey, r.signature as BufferSource,
      remoteAccessMessage(node, op, 0, r.expiresAtMs as number, hex) as BufferSource);
    expect(await verify('tailscale-on', 'laptop')).toBe(true);
    expect(await verify('off', 'laptop')).toBe(false);
    expect(await verify('tailscale-on', 'desktop')).toBe(false);
    const off = await signRemoteAccess(device, 'laptop', false, 1_000);
    expect(off.operation).not.toBe(r.operation);
    expect(toHex(off.nonce as Uint8Array)).not.toBe(hex);
  });
  it('says each refusal with a key of its own and the rest as "did not go through"', () => {
    expect(remoteAccessErrorKey('remote.password_required')).toBe('reach-access-err-password');
    expect(remoteAccessErrorKey('node.policy_denied', 'remote_from_window_off')).toBe('reach-access-err-policy');
    expect(remoteAccessErrorKey('node.policy_denied', 'other')).toBe('reach-access-err-other');
    expect(remoteAccessErrorKey('auth.forbidden')).toBe('reach-access-err-limited');
    expect(remoteAccessErrorKey('remote.not_hub_machine')).toBe('reach-access-err-offline');
    expect(remoteAccessErrorKey('remote.failed')).toBe('reach-access-err-other');
    expect(remoteAccessErrorKey(undefined)).toBe('reach-access-err-other');
  });
});
