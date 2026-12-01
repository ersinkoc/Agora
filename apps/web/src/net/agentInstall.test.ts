import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { actionBytes, installErrorKey, installMessage, packagesOf, planHolds, planOf, signInstall, sourceHost, type InstallAction } from './agentInstall';
import { thisDevice } from './approval';
import { t } from '../i18n';

const hex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
const unhex = (s: string) => new Uint8Array((s.match(/../g) ?? []).map((x) => parseInt(x, 16)));

interface Case { name: string; action: Record<string, unknown>; action_bytes_hex: string; action_hash: string; nonce: string; expires_at_ms: number; signed_hex: string }
const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/agent-install-v1.json', 'utf8')) as { cases: Case[] };

const actionOf = (a: Record<string, unknown>): InstallAction => ({
  nodeId: a.node_id as string, name: a.name as string, display: a.display as string, version: a.version as string,
  installedVersion: a.installed_version as string, change: a.change as number, installer: a.installer as string,
  platform: a.platform as string, url: a.url as string, sha256: a.sha256 as string, archivePath: a.archive_path as string,
  publisher: a.publisher as string, publisherKey: a.publisher_key as string, signatureKey: a.signature_key as string,
  targetDir: a.target_dir as string, launcher: a.launcher as string, listVersion: a.list_version as number, verifyArgs: a.verify_args as string[],
});

it('builds the same plan and signed bytes as the node (agent-install-v1 vectors)', async () => {
  for (const c of vectors.cases) {
    const a = actionOf(c.action);
    expect(hex(actionBytes(a)), c.name).toBe(c.action_bytes_hex);
    const hash = unhex(c.action_hash);
    expect(hex(installMessage(a.nodeId, a.name, a.version, hash, c.nonce, c.expires_at_ms)), c.name).toBe(c.signed_hex);
    // The window signs only a hash it computed itself from the fields it shows, for that machine.
    expect(await planHolds(a.nodeId, { action: a, hash }), c.name).toBe(true);
    expect(await planHolds('another-machine', { action: a, hash }), c.name).toBe(false);
    expect(await planHolds(a.nodeId, { action: { ...a, url: `${a.url}x` }, hash }), c.name).toBe(false);
  }
});

it('signs the plan for this machine with a fresh nonce, valid for two minutes', async () => {
  const c = vectors.cases[0]!;
  const plan = { action: actionOf(c.action), hash: unhex(c.action_hash) };
  const device = await thisDevice({ load: async () => undefined, save: async () => {} });
  const before = Date.now();
  const a = await signInstall(device, plan.action.nodeId, plan, plan.action.version);
  expect(a.nonce).toMatch(/^[0-9a-f]{32}$/);
  expect(a.expiresAtMs - before).toBeGreaterThanOrEqual(119_000);
  expect(a.expiresAtMs - before).toBeLessThanOrEqual(10 * 60_000);
  const verify = (m: Uint8Array) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.publicKey, a.signature as BufferSource, m as BufferSource);
  expect(await verify(installMessage(plan.action.nodeId, plan.action.name, plan.action.version, plan.hash, a.nonce, a.expiresAtMs))).toBe(true);
  expect(await verify(installMessage('other', plan.action.name, plan.action.version, plan.hash, a.nonce, a.expiresAtMs))).toBe(false);
});

it('reads the list and the plan as the machine sends them', () => {
  const list = packagesOf({ listVersion: 3, packages: [
    { name: 'codex', display: 'Codex', publisher: 'openai', version: '0.9.0', installedVersion: '0.8.0', state: 3, installedByYou: false, changelog: 'https://example.org/c', keptVersions: ['0.7.0'] },
    { name: 'x', state: 9 as never, changelog: 'javascript:alert(1)' },
  ] });
  expect(list[0]).toMatchObject({ name: 'codex', state: 'outdated', installedVersion: '0.8.0', changelog: 'https://example.org/c' });
  expect(list[0]?.kept).toEqual(['0.7.0']);
  expect(list[1]).toMatchObject({ state: 'unknown', changelog: '', kept: [] });
  expect(planOf(null)).toBeUndefined();
  expect(planOf({ action: { nodeId: 'n', name: 'codex', listVersion: 7 }, actionHash: new Uint8Array(32) })?.action.listVersion).toBe(7);
  expect(sourceHost('https://downloads.example.org/a.tar.gz')).toBe('downloads.example.org');
  expect(sourceHost('nonsense')).toBe('');
});

it('words every refusal from the locale', () => {
  for (const code of ['agent.install.approval_mismatch', 'agent.install.in_progress', 'agent.install.downgrade', 'node.policy_denied', 'auth.forbidden', 'protocol.capability_missing', 'something.else']) {
    const key = installErrorKey(code);
    expect(t(key), code).not.toBe(key);
  }
});
