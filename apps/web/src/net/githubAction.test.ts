import { expect, test } from 'vitest';
import Long from 'long';
import vector from '../../../../schema/fixtures/signing/github-action-v1.json';
import { githubActionBytes, signGitHubAction } from './githubAction';
import { thisDevice } from './approval';

test('canonical GitHub decision preserves large ids, unicode and outbound whitespace', async () => {
  const bytes = (hex: string) => Uint8Array.from(hex.match(/../g) ?? [], byte => parseInt(byte, 16));
  const action = {
    nodeId: vector.node, projectId: vector.project, repositoryId: Long.fromString(vector.repository_id, true),
    actionId: bytes(vector.action_id), bindingRevision: bytes(vector.binding_revision),
    providerRevision: vector.provider_revision, canExecute: true, expiresAtMs: Date.now() + 180_000,
    input: { kind: vector.kind, number: vector.number, operation: vector.operation, text: vector.text },
  } as Parameters<typeof githubActionBytes>[0];
  const decision = { deviceId: vector.device, nonce: bytes(vector.nonce), expiresAtMs: Long.fromString(vector.expires_at_ms, true) };
  expect(githubActionBytes(action, decision)).toEqual(bytes(vector.payload_hex));
  const device = await thisDevice({ load: async () => undefined, save: async () => {} });
  const signed = await signGitHubAction(device, action);
  const verify = (prepared: typeof action) => crypto.subtle.verify(
    { name: 'ECDSA', hash: 'SHA-256' }, device.keys.publicKey, signed.signature as Uint8Array<ArrayBuffer>,
    githubActionBytes(prepared, signed) as Uint8Array<ArrayBuffer>,
  );
  expect(await verify(action)).toBe(true);
  expect(await verify({ ...action, input: { ...action.input, text: vector.text.trim() } })).toBe(false);
  await expect(signGitHubAction(device, { ...action, expiresAtMs: 1 })).rejects.toThrow();
});
