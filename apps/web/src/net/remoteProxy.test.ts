// ADR-0067 Amendment B (t-15510): the window signs the same bytes as the machine, checks a name and a header as the machine does, and says
// each refusal in words.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { toHex } from './approval';
import { REMOTE_PROXY_DECISION_MS, checkedHeader, checkedHost, remoteProxyErrorKey, remoteProxyMessage, signRemoteProxy } from './remoteProxy';

interface Case { name: string; node_id: string; signer_device_id: string; operation: 'proxy-on' | 'proxy-off'; header: string; host: string; expires_at_ms: number; nonce: string; signed_hex: string }
const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/remote-proxy-v1.json', 'utf8')) as { cases: Case[] };

describe('a signed public name of a proxy', () => {
  it('signs the same bytes as the machine (remote-proxy-v1 vectors)', () => {
    expect(vectors.cases.length).toBeGreaterThan(1);
    for (const c of vectors.cases) {
      expect(toHex(remoteProxyMessage(c.node_id, c.signer_device_id, c.operation, c.header, c.host, c.expires_at_ms, c.nonce)), c.name).toBe(c.signed_hex);
    }
  });
  it('signs exactly that machine, device, operation, header and name, valid for a short while, with a fresh nonce each time', async () => {
    const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
    const device = { id: 'browser', keys, publicKeyHex: '' };
    const r = await signRemoteProxy(device, 'laptop', true, 'cf-connecting-ip', 'hub.example.com', 1_000);
    expect(r.expiresAtMs).toBe(1_000 + REMOTE_PROXY_DECISION_MS);
    expect(REMOTE_PROXY_DECISION_MS).toBeLessThanOrEqual(5 * 60_000);
    expect((r.nonce as Uint8Array).length).toBe(16);
    expect([r.header, r.host, r.signerDeviceId]).toEqual(['cf-connecting-ip', 'hub.example.com', 'browser']);
    const hex = toHex(r.nonce as Uint8Array);
    const verify = (node: string, signer: string, op: 'proxy-on' | 'proxy-off', header: string, host: string) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' },
      keys.publicKey, r.signature as BufferSource, remoteProxyMessage(node, signer, op, header, host, r.expiresAtMs as number, hex) as BufferSource);
    expect(await verify('laptop', 'browser', 'proxy-on', 'cf-connecting-ip', 'hub.example.com')).toBe(true);
    expect(await verify('desktop', 'browser', 'proxy-on', 'cf-connecting-ip', 'hub.example.com')).toBe(false);
    expect(await verify('laptop', 'other', 'proxy-on', 'cf-connecting-ip', 'hub.example.com')).toBe(false);
    expect(await verify('laptop', 'browser', 'proxy-off', 'cf-connecting-ip', 'hub.example.com')).toBe(false);
    expect(await verify('laptop', 'browser', 'proxy-on', 'x-real-ip', 'hub.example.com')).toBe(false);
    expect(await verify('laptop', 'browser', 'proxy-on', 'cf-connecting-ip', 'evil.example.com')).toBe(false);
    const again = await signRemoteProxy(device, 'laptop', true, 'cf-connecting-ip', 'hub.example.com', 1_000);
    expect(toHex(again.nonce as Uint8Array)).not.toBe(hex);
  });
  it('takes a name and a header as the machine does (agora_hub::proxy), in their signed form', () => {
    expect(checkedHost('Hub.Example.COM.')).toBe('hub.example.com');
    expect(checkedHost(' agora.example.com ')).toBe('agora.example.com');
    for (const bad of ['', 'localhost', 'a.localhost', 'hub', '10.0.0.1', 'https://hub.example.com', 'hub.example.com:443', '*.example.com',
      '-a.example.com', 'a-.example.com', 'hüb.example.com', `${'a'.repeat(64)}.com`, `${'a.'.repeat(127)}com`]) expect(checkedHost(bad), bad).toBeUndefined();
    expect(checkedHeader('CF-Connecting-IP')).toBe('cf-connecting-ip');
    for (const bad of ['', 'host', 'Cookie', 'origin', 'x forwarded', '-x', 'x_y', 'a'.repeat(65)]) expect(checkedHeader(bad), bad).toBeUndefined();
  });
  it('says the machine\'s own refusals with keys of their own and the rest as A3 says them', () => {
    expect(remoteProxyErrorKey('remote.password_required')).toBe('reach-proxy-err-password');
    expect(remoteProxyErrorKey('remote.proxy_changed')).toBe('reach-proxy-err-changed');
    expect(remoteProxyErrorKey('remote.proxy_busy')).toBe('reach-proxy-err-busy');
    expect(remoteProxyErrorKey('remote.log_unsaved')).toBe('reach-proxy-err-unsaved');
    expect(remoteProxyErrorKey('remote.proxy_host_invalid')).toBe('reach-proxy-err-host');
    expect(remoteProxyErrorKey('remote.proxy_header_invalid')).toBe('reach-proxy-err-header');
    expect(remoteProxyErrorKey('node.policy_denied', 'remote_from_window_off')).toBe('reach-access-err-policy');
    expect(remoteProxyErrorKey('auth.forbidden')).toBe('reach-access-err-limited');
    expect(remoteProxyErrorKey('protocol.capability_missing')).toBe('reach-access-err-offline');
    expect(remoteProxyErrorKey('remote.failed')).toBe('reach-access-err-other');
  });
});
