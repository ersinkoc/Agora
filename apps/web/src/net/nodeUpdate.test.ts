import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { LOCAL_NETWORK_HINT_AFTER_MS, MAX_MANIFEST_BYTES, MAX_PROGRAM_BYTES, channelOf, compareVersions, localNetworkHint, nodeUpdateMessage, offerFor, signUpdate, updatable, updateErrorKey, versionShape } from './nodeUpdate';
import { toHex } from './approval';

interface Case {
  name: string; node_id: string; version: string; channel: string; target: string; manifest_sha256: string; binary_sha256: string;
  expires_at_ms: number; nonce: string; signed_hex: string;
}
const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/node-update-v1.json', 'utf8')) as { cases: Case[] };

describe('node updates (ADR-0019 Amendment A)', () => {
  it('signs the same bytes as the node (node-update-v1 vectors)', () => {
    for (const c of vectors.cases) {
      const bytes = nodeUpdateMessage({
        nodeId: c.node_id, version: c.version, channel: c.channel, target: c.target, manifestSha256: c.manifest_sha256,
        binarySha256: c.binary_sha256, expiresAtMs: c.expires_at_ms, nonce: c.nonce,
      });
      expect(toHex(bytes), c.name).toBe(c.signed_hex);
    }
  });

  it('orders versions as the node does and reads their channel', () => {
    const v = ['0.3.50', '0.3.9', '0.3.50-preview.2', '0.3.50-preview.10', '0.4.0', '0.3.49'];
    expect([...v].sort(compareVersions)).toEqual(['0.3.9', '0.3.49', '0.3.50-preview.2', '0.3.50-preview.10', '0.3.50', '0.4.0']);
    expect(channelOf('0.3.51-preview.1')).toBe('preview');
    expect(channelOf('0.3.51')).toBe('stable');
    for (const bad of ['', '0.3', 'v0.3.50', '0.3.50-rc.1', '../0.3.50']) expect(versionShape(bad), bad).toBe(false);
  });

  const target = 'x86_64-unknown-linux-gnu';
  const entry = (version: string, sha = 'a'.repeat(64), t = target) => ({
    version, channel: channelOf(version), manifest: new TextEncoder().encode(`{"version":"${version}"}\n`),
    targets: [{ target: t, file: `agora-${t}`, size: 3, sha256: sha }],
  });

  it('offers the newest release of the channel, newer than the machine and not newer than the hub', async () => {
    const releases = [entry('0.3.50'), entry('0.3.52'), entry('0.3.51'), entry('0.3.53-preview.1')];
    const offer = await offerFor(releases, '0.3.49', target, 'stable', '0.3.51');
    expect(offer?.version).toBe('0.3.51');
    expect(offer?.manifestSha256).toMatch(/^[0-9a-f]{64}$/);
    expect(offer?.binarySha256).toBe('a'.repeat(64));
    // Nothing newer than it runs; another channel; no binary for its target; a malformed entry hash.
    expect(await offerFor(releases, '0.3.51', target, 'stable', '0.3.51')).toBeUndefined();
    expect((await offerFor(releases, '0.3.49', target, 'preview', '0.3.53-preview.1'))?.version).toBe('0.3.53-preview.1');
    expect(await offerFor(releases, '0.3.49', 'aarch64-apple-darwin', 'stable', '0.3.52')).toBeUndefined();
    expect(await offerFor([entry('0.3.50', 'XYZ')], '0.3.49', target, 'stable', '0.3.52')).toBeUndefined();
    expect(await offerFor(releases, '0.3.49', '', 'stable', '0.3.52')).toBeUndefined();
  });

  it('skips a release a node would refuse for its size, offering the next one that fits', async () => {
    const big = { ...entry('0.3.52'), manifest: new Uint8Array(MAX_MANIFEST_BYTES + 1) };
    const huge = entry('0.3.51');
    huge.targets[0]!.size = MAX_PROGRAM_BYTES + 1;
    const releases = [big, huge, entry('0.3.50')];
    expect((await offerFor(releases, '0.3.49', target, 'stable', '0.3.52'))?.version).toBe('0.3.50');
    const edge = entry('0.3.51');
    edge.targets[0]!.size = MAX_PROGRAM_BYTES;
    expect((await offerFor([edge, { ...entry('0.3.52'), manifest: new Uint8Array(MAX_MANIFEST_BYTES) }], '0.3.49', target, 'stable', '0.3.52'))?.version).toBe('0.3.52');
  });

  it('signs a decision that verifies under the device key over exactly those bytes', async () => {
    const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']);
    const offer = { version: '0.3.50', channel: 'stable', target, manifestSha256: 'c'.repeat(64), binarySha256: 'd'.repeat(64), size: 3 };
    const u = await signUpdate({ id: 'browser', keys, publicKeyHex: '' }, 'laptop', offer, 1_700_000_000_000);
    expect(u.expiresAtMs).toBe(1_700_000_000_000 + 5 * 60_000);
    expect(u.nonce).toMatch(/^[0-9a-f]{32}$/);
    const bytes = nodeUpdateMessage({
      nodeId: 'laptop', version: '0.3.50', channel: 'stable', target, manifestSha256: 'c'.repeat(64), binarySha256: 'd'.repeat(64),
      expiresAtMs: u.expiresAtMs as number, nonce: u.nonce as string,
    });
    const ok = await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, keys.publicKey, u.signature as BufferSource, bytes as BufferSource);
    expect(ok).toBe(true);
  });

  it('names each refusal', () => {
    expect(updateErrorKey('update.too_large')).toBe('machine-update-err-too-large');
    expect(updateErrorKey('update.not_newer')).toBe('machine-update-err-not-newer');
    expect(updateErrorKey('update.supervisor_too_old')).toBe('machine-update-err-supervisor-too-old');
    expect(updateErrorKey('protocol.capability_missing')).toBe('machine-update-err-capability');
    expect(updateErrorKey('something.else')).toBe('machine-update-err-other');
  });

  it('offers an update only to a machine that is online, takes updates and names its target, channel and version', () => {
    const m = { id: 'mac', name: 'mac', os: 'macos', online: true, agentsRunning: 0, lastSeenMs: 0, build: '0.3.49', takesUpdates: true,
      releaseTarget: 'aarch64-apple-darwin', updateChannel: 'stable' };
    expect(updatable(m)).toBe(true);
    for (const over of [{ online: false }, { takesUpdates: false }, { releaseTarget: '' }, { updateChannel: '' }, { build: 'dev' }]) {
      expect(updatable({ ...m, ...over }), JSON.stringify(over)).toBe(false);
    }
  });

  // t-601: a Mac that stays out of reach after restarting into an update may lack the Local Network permission.
  describe('the Local Network hint', () => {
    const at = 1_000_000;
    const mac = { os: 'macos', online: false, build: '0.3.52', update: { version: '0.3.53', stage: 'restarting', code: '', atMs: at } };
    const later = at + LOCAL_NETWORK_HINT_AFTER_MS;

    it('shows for a Mac still out of reach after restarting into an update, once the wait is over', () => {
      expect(localNetworkHint(mac, later)).toBe(true);
      expect(localNetworkHint(mac, later + 3_600_000)).toBe(true);
    });

    it('waits for the supervisor start check and its margin', () => {
      expect(LOCAL_NETWORK_HINT_AFTER_MS).toBe(90_000);
      expect(localNetworkHint(mac, later - 1)).toBe(false);
      expect(localNetworkHint(mac, at)).toBe(false);
    });

    it('is only for a Mac', () => {
      for (const os of ['linux', 'windows', '']) expect(localNetworkHint({ ...mac, os }, later), os).toBe(false);
    });

    it('goes once the machine is back, also when it came back with the new version and left again', () => {
      expect(localNetworkHint({ ...mac, online: true }, later)).toBe(false);
      expect(localNetworkHint({ ...mac, build: '0.3.53' }, later)).toBe(false);
    });

    it('needs the machine to have said it was restarting', () => {
      expect(localNetworkHint({ ...mac, update: undefined }, later)).toBe(false);
      for (const stage of ['downloading', 'verifying', 'done', 'refused', 'put_back']) {
        expect(localNetworkHint({ ...mac, update: { ...mac.update, stage } }, later), stage).toBe(false);
      }
    });
  });
});
