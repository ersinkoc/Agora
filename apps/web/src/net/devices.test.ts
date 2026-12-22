import { describe, expect, it, vi } from 'vitest';
import vectors from '../../../../schema/fixtures/signing/device-trust-v1.json';
import { thisDevice, toHex, type KeyStore } from './approval';
import { applyEvent, fromSnapshot } from './view';
import { askMessage, browserName, canBeApprovedOn, deviceLabel, endorseMessage, fingerprint, fromHex, registerMessage, registrationVerifies, revokeMessage, signAsk, signEndorsement, signRegistration, trustedBy, updateDirectory, waitingForApproval, watchDirectory } from './devices';

function memoryStore(): KeyStore {
  let saved: Awaited<ReturnType<KeyStore['load']>>;
  return { load: async () => saved, save: async (d) => { saved = d; } };
}

const ES256 = { name: 'ECDSA', hash: 'SHA-256' } as const;

describe('device endorsements (ADR-0061)', () => {
  it('signs the bytes the node and the terminal client build, and the vectors\' signatures verify', async () => {
    const endorser = await crypto.subtle.importKey('raw', fromHex(vectors.endorser_public_key) as BufferSource, { name: 'ECDSA', namedCurve: 'P-256' }, false, ['verify']);
    for (const c of vectors.endorsements) {
      const m = endorseMessage({ deviceId: c.device_id, publicKey: fromHex(c.public_key), name: c.name, nodes: c.nodes, issuedAtMs: c.issued_at_ms, expiresAtMs: c.expires_at_ms, endorserDeviceId: c.endorser_device_id });
      expect(toHex(m), c.case).toBe(c.hex);
      expect(await crypto.subtle.verify(ES256, endorser, fromHex(c.signature) as BufferSource, m as BufferSource), c.case).toBe(true);
    }
    for (const c of vectors.revocations) {
      const m = revokeMessage(c.device_id, c.issued_at_ms, c.revoker_device_id);
      expect(toHex(m), c.case).toBe(c.hex);
      expect(await crypto.subtle.verify(ES256, endorser, fromHex(c.signature) as BufferSource, m as BufferSource)).toBe(true);
    }
  });

  it('proves it holds its key when it registers and asks, as the hub and the node check', async () => {
    const key = await crypto.subtle.importKey('raw', fromHex(vectors.endorser_public_key) as BufferSource, { name: 'ECDSA', namedCurve: 'P-256' }, false, ['verify']);
    for (const c of vectors.registrations) {
      const m = registerMessage(c.device_id, c.name, fromHex(c.public_key), c.signed_at_ms);
      expect(toHex(m), c.case).toBe(c.hex);
      expect(await crypto.subtle.verify(ES256, key, fromHex(c.signature) as BufferSource, m as BufferSource)).toBe(true);
    }
    for (const c of vectors.asks) expect(toHex(askMessage(c.device_id, c.signed_at_ms))).toBe(c.hex);
    const me = await thisDevice(memoryStore());
    const r = await signRegistration(me, 'Firefox · Linux', 1_700_000_000_000);
    expect(await crypto.subtle.verify(ES256, me.keys.publicKey, r.signature as BufferSource, registerMessage(me.id, 'Firefox · Linux', fromHex(me.publicKeyHex), 1_700_000_000_000) as BufferSource)).toBe(true);
    expect(await registrationVerifies({ ...r, registrationSignature: r.signature })).toBe(true);
    expect(await registrationVerifies({ ...r, name: 'Renamed by the hub', registrationSignature: r.signature })).toBe(false);
    const other = await thisDevice(memoryStore());
    expect(await registrationVerifies({ ...r, publicKey: fromHex(other.publicKeyHex), registrationSignature: r.signature })).toBe(false);
    const a = await signAsk(me, 1_700_000_000_500);
    expect(await crypto.subtle.verify(ES256, me.keys.publicKey, a.signature as BufferSource, askMessage(me.id, 1_700_000_000_500) as BufferSource)).toBe(true);
  });

  it('shows the same fingerprint as every other client', async () => {
    for (const f of vectors.fingerprints) expect(await fingerprint(fromHex(f.public_key))).toBe(f.fingerprint);
  });

  it('signs an endorsement for 90 days with this browser\'s key', async () => {
    const me = await thisDevice(memoryStore());
    const other = await thisDevice(memoryStore());
    const e = await signEndorsement(me, { deviceId: other.id, publicKey: fromHex(other.publicKeyHex), name: 'Phone' }, ['laptop'], 1_700_000_000_000);
    expect(e.expiresAtMs).toBe(1_700_000_000_000 + 90 * 86_400_000);
    expect(e.endorserDeviceId).toBe(me.id);
    const m = endorseMessage({ deviceId: other.id, publicKey: fromHex(other.publicKeyHex), name: 'Phone', nodes: ['laptop'], issuedAtMs: 1_700_000_000_000, expiresAtMs: e.expiresAtMs as number, endorserDeviceId: me.id });
    expect(await crypto.subtle.verify(ES256, me.keys.publicKey, e.signature as BufferSource, m as BufferSource)).toBe(true);
  });

  it('knows which machines trust a device, when another device could approve it, and who waits', () => {
    const trusted = new Map([['laptop', ['web-old']], ['vps', ['web-old', 'web-new']], ['pi', []]]);
    expect(trustedBy(trusted, 'web-new')).toEqual(['vps']);
    expect(trustedBy(trusted, 'web-old')).toEqual(['laptop', 'vps']);
    const mine = [{ deviceId: 'web-old' }, { deviceId: 'web-new', approvalAskedMs: 5 }, { deviceId: 'web-gone', approvalAskedMs: 5, revokedMs: 9 }];
    expect(canBeApprovedOn(trusted, 'laptop', mine, 'web-new')).toBe(true);
    expect(canBeApprovedOn(trusted, 'pi', mine, 'web-new')).toBe(false);
    expect(canBeApprovedOn(trusted, 'laptop', mine, 'web-old')).toBe(false); // only itself there
    expect(waitingForApproval(mine, 'web-old').map((d) => d.deviceId)).toEqual(['web-new']);
    expect(waitingForApproval(mine, 'web-new')).toEqual([]);
  });

  it('names the browser the way a person would', () => {
    expect(browserName('Mozilla/5.0 (X11; Linux x86_64; rv:128.0) Gecko/20100101 Firefox/128.0')).toBe('Firefox · Linux');
    expect(browserName('Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Safari/605.1.15')).toBe('Safari · macOS');
    expect(browserName('Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0 Safari/537.36 Edg/126.0')).toBe('Edge · Windows');
    expect(browserName('')).toBe('Browser');
  });

  it('names the desktop app as such, not by its web view (t-395)', () => {
    const mac = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 14_5) AppleWebKit/605.1.15 (KHTML, like Gecko)';
    expect(browserName(mac, false)).toBe('Browser · macOS');
    expect(browserName(mac, true)).toBe('Desktop app · macOS');
    expect(browserName('Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0 Safari/537.36 Edg/126.0', true)).toBe('Desktop app · Windows');
  });

  it('follows which devices each machine trusts, from the snapshot and then live', () => {
    const v = fromSnapshot({ pos: 1, nodes: [{ nodeId: 'laptop', online: true, trustedDeviceIds: ['web-old'] }, { nodeId: 'vps', online: true }] });
    expect(trustedBy(v.trusted, 'web-old')).toEqual(['laptop']);
    applyEvent(v, 2, { producerId: 'vps', seq: 1, body: 'nodeTrustedDevices', nodeTrustedDevices: { deviceIds: ['web-old', 'web-new'] } } as never);
    expect(trustedBy(v.trusted, 'web-old')).toEqual(['laptop', 'vps']);
    applyEvent(v, 3, { producerId: 'laptop', seq: 1, body: 'nodeTrustedDevices', nodeTrustedDevices: { deviceIds: [] } } as never);
    expect(trustedBy(v.trusted, 'web-old')).toEqual(['vps']);
  });
});

describe('device labels', () => {
  it('tells two browsers of the same kind on the same system apart by the end of their ids', () => {
    const a = deviceLabel('Chrome · Windows', 'web-0123456789ab3f2a');
    const b = deviceLabel('Chrome · Windows', 'web-0123456789ab77c1');
    expect(a).toBe('Chrome · Windows · 3f2a');
    expect(b).toBe('Chrome · Windows · 77c1');
    expect(a).not.toBe(b);
    // Short ids from before ADR-0061's review, an id without a dash, and no name.
    expect(deviceLabel('Firefox · Linux', 'web-abc')).toBe('Firefox · Linux · abc');
    expect(deviceLabel('Terminal', 'tui7d9e')).toBe('Terminal · 7d9e');
    expect(deviceLabel('', 'web-0123')).toBe('web-0123');
    expect(deviceLabel(undefined, 'web-0123')).toBe('web-0123');
  });
  it('makes a remote device name visible', () => {
    const label = deviceLabel('Grü\u3164ße\u202e', 'web-0123456789ab3f2a');
    expect(label).toBe('Grü\\u{3164}ße\\u{202e} · 3f2a');
    expect([...label].some((c) => ['\u3164', '\u202e'].includes(c))).toBe(false);
  });
  it('verifies remote device labels across isolate and control characters', () => {
    const label = deviceLabel('İş\u2066\u0001', 'web-0123456789ab77c1');
    expect(label).toBe('İş\\u{2066}\\u{1} · 77c1');
    expect([...label].filter((c) => ['\u2066', '\u0001'].includes(c))).toEqual([]);
  });
});

it('reuses only identical device records, including their trust and revocation fields', () => {
  const d = { deviceId: 'other', name: 'Phone', publicKey: Uint8Array.of(1), registrationSignature: Uint8Array.of(2), endorsedBy: ['me'] };
  const self = { deviceId: 'me' };
  const current = { devices: [d, self] };
  const copy = { ...d, publicKey: d.publicKey.slice(), registrationSignature: d.registrationSignature.slice(), endorsedBy: ['me'] };
  expect(updateDirectory(current, { devices: [copy, self] })).toBe(current);
  const $unknowns = [Uint8Array.of(120, 1)];
  for (const change of [{ publicKey: Uint8Array.of(2) }, { registrationSignature: Uint8Array.of(3) }, { signedAtMs: 1 },
    { approvalAskedMs: 1 }, { revokedMs: 1 }, { endorsedBy: ['other'] }, { lastUsedMs: 2 }, { $unknowns }]) {
    const next = { devices: [{ ...d, ...change }, self] };
    expect(updateDirectory(current, next)).toBe(next);
  }
  for (const next of [{ devices: [self, d] }, { devices: [] }, { ...current, $unknowns }]) {
    expect(updateDirectory(current, next)).toBe(next);
    expect(updateDirectory(next, current)).toBe(current);
  }
});

it('retries a rejected device check, stops on a verdict and cancels when the directory changes', async () => {
  const d = { deviceId: 'd', publicKey: new Uint8Array(65), registrationSignature: new Uint8Array(64) };
  vi.useFakeTimers();
  const verify = vi.spyOn(crypto.subtle, 'verify').mockRejectedValueOnce(new Error('busy')).mockResolvedValue(true);
  vi.spyOn(crypto.subtle, 'importKey').mockResolvedValue({} as CryptoKey);
  const digest = vi.spyOn(crypto.subtle, 'digest').mockRejectedValueOnce(new Error('busy')).mockResolvedValue(new ArrayBuffer(32));
  const proven = vi.fn(), prints = vi.fn();
  let stop = watchDirectory([d], undefined, prints, proven);
  try {
    await vi.advanceTimersByTimeAsync(0);
    expect(proven).toHaveBeenLastCalledWith(new Set());
    await vi.advanceTimersByTimeAsync(15_000);
    expect(proven).toHaveBeenLastCalledWith(new Set(['d']));
    expect(prints.mock.lastCall?.[0].get('d')).toBeTruthy();
    expect(digest).toHaveBeenCalledTimes(2);
    stop();
    verify.mockResolvedValue(false);
    stop = watchDirectory([d], undefined, prints, proven);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(proven).toHaveBeenLastCalledWith(new Set());
    expect(verify).toHaveBeenCalledTimes(3);
    stop();
    verify.mockRejectedValueOnce(new Error('busy'));
    stop = watchDirectory([d], undefined, prints, proven);
    await vi.advanceTimersByTimeAsync(0);
    stop();
    await vi.advanceTimersByTimeAsync(30_000);
    expect(verify).toHaveBeenCalledTimes(4);
  } finally {
    stop();
    vi.restoreAllMocks();
    vi.useRealTimers();
  }
});

it('does not keep retrying when the page has no WebCrypto', async () => {
  vi.useFakeTimers();
  vi.stubGlobal('crypto', {});
  const proven = vi.fn();
  const stop = watchDirectory([{ deviceId: 'd', publicKey: new Uint8Array(65), registrationSignature: new Uint8Array(64) }], undefined, vi.fn(), proven);
  try {
    await vi.advanceTimersByTimeAsync(30_000);
    expect(proven).toHaveBeenCalledExactlyOnceWith(new Set());
    expect(vi.getTimerCount()).toBe(0);
  } finally {
    stop();
    vi.unstubAllGlobals();
    vi.useRealTimers();
  }
});
