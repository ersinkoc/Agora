import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import Long from 'long';
import { agora } from '../gen/agora.js';
import { toHex } from './approval';
import { boardFinishMessage, signBoardFinish, signedBoardFinish } from './boardFinish';

interface Vector {
  name: string;
  writer: string;
  project: string;
  task: string;
  target: 'done' | 'review';
  claim_revision: string;
  reason: string;
  device: string;
  nonce: string;
  expires_at_ms: string;
  hex: string;
}
const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/board-finish-v1.json', 'utf8')) as { cases: Vector[] };

it('signs the board finish vectors, including UTF-8, an empty reason and wide revisions', () => {
  expect(vectors.cases.length).toBe(3);
  for (const c of vectors.cases) {
    expect(toHex(boardFinishMessage(c.writer, c.project, {
      taskId: c.task, target: c.target, claimRevision: BigInt(c.claim_revision), reason: c.reason,
    }, {
      deviceId: c.device, nonce: c.nonce, expiresAtMs: Number(c.expires_at_ms),
    })), c.name).toBe(c.hex);
  }
});

it('signs the machine, project, task, target, claim and reason with a fresh device authorization', async () => {
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const device = { id: 'web-1', keys, publicKeyHex: '' };
  const finish = { taskId: 't-1', target: 'done', claimRevision: 9007199254740993n, reason: 'fixed' } as const;
  const authorization = await signBoardFinish(device, 'laptop', 'project', finish);
  expect(authorization.nonce).toMatch(/^[a-f0-9]{32}$/);
  expect(authorization.expiresAtMs).toBeGreaterThan(Date.now());
  expect(authorization.expiresAtMs).toBeLessThanOrEqual(Date.now() + 5 * 60 * 1000);
  const verifies = (bytes: Uint8Array) => crypto.subtle.verify(
    { name: 'ECDSA', hash: 'SHA-256' }, keys.publicKey, authorization.signature as BufferSource, bytes as BufferSource);
  expect(await verifies(boardFinishMessage('laptop', 'project', finish, authorization))).toBe(true);
  expect(await verifies(boardFinishMessage('desk', 'project', finish, authorization))).toBe(false);
  expect(await verifies(boardFinishMessage('laptop', 'other', finish, authorization))).toBe(false);
  expect(await verifies(boardFinishMessage('laptop', 'project', { ...finish, target: 'review' }, authorization))).toBe(false);
  expect(await verifies(boardFinishMessage('laptop', 'project', { ...finish, claimRevision: 9007199254740992n }, authorization))).toBe(false);
  expect(await verifies(boardFinishMessage('laptop', 'project', { ...finish, reason: 'fixed!' }, authorization))).toBe(false);
});

it('sends the claim as read and signs its exact digits', async () => {
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const device = { id: 'web-1', keys, publicKeyHex: '' };
  const wide = Long.fromString('9007199254740993', true);
  const sent = await signedBoardFinish(device, 'laptop', 'project', 't-1', 'review', wide, 'please verify');
  expect(sent.claimRevision).toBe(wide);
  expect(sent.target).toBe(agora.v1.TaskFinishTarget.TASK_FINISH_TARGET_REVIEW);
  const authorization = sent.authorization!;
  const bytes = boardFinishMessage('laptop', 'project', {
    taskId: 't-1', target: 'review', claimRevision: 9007199254740993n, reason: 'please verify',
  }, { deviceId: authorization.deviceId!, nonce: authorization.nonce!, expiresAtMs: Number(authorization.expiresAtMs) });
  expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, keys.publicKey,
    authorization.signature as BufferSource, bytes as BufferSource)).toBe(true);
});
