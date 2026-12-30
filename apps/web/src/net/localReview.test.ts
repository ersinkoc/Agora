import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import Long from 'long';
import { agora } from '../gen/agora.js';
import { toHex } from './approval';
import { authorizeLocalReview, localReviewMessage, signLocalReview } from './localReview';

interface Vector {
  name: string;
  writer: string;
  project: string;
  task: string;
  report_revision: string;
  decision: 'accept' | 'return';
  device: string;
  nonce: string;
  expires_at_ms: string;
  return_note?: string;
  hex: string;
}
const vectors = JSON.parse(readFileSync('../../schema/fixtures/signing/local-task-review-v1.json', 'utf8')) as { cases: Vector[] };

it('signs the node-local Review vectors, including UTF-8 and wide revisions', () => {
  for (const c of vectors.cases) {
    expect(toHex(localReviewMessage(c.writer, {
      projectId: c.project, taskId: c.task, reportRevision: BigInt(c.report_revision), decision: c.decision,
    }, {
      deviceId: c.device, nonce: c.nonce, expiresAtMs: Number(c.expires_at_ms),
    })), c.name).toBe(c.hex);
  }
});

const wordVectors = JSON.parse(readFileSync('../../schema/fixtures/signing/local-task-review-v2.json', 'utf8')) as { cases: Vector[] };

it('signs a Return with words as the v2 vectors say, counting UTF-8 bytes (ADR-0125 Amendment E)', () => {
  for (const c of wordVectors.cases) {
    expect(toHex(localReviewMessage(c.writer, {
      projectId: c.project, taskId: c.task, reportRevision: BigInt(c.report_revision), decision: c.decision, returnNote: c.return_note,
    }, {
      deviceId: c.device, nonce: c.nonce, expiresAtMs: Number(c.expires_at_ms),
    })), c.name).toBe(c.hex);
  }
});

it('signs the words with the decision: other words, or none, do not verify', async () => {
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const device = { id: 'web-1', keys, publicKeyHex: '' };
  const request = { projectId: 'project', taskId: 't-1', reportRevision: Long.fromNumber(3, true),
    decision: agora.v1.TaskReviewDecision.TASK_REVIEW_DECISION_RETURN, returnNote: 'Önce testi yaz.' };
  const sent = await authorizeLocalReview(device, 'laptop', request);
  expect(sent.returnNote).toBe('Önce testi yaz.');
  const verifies = (returnNote?: string) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, keys.publicKey,
    sent.authorization.signature as BufferSource,
    localReviewMessage('laptop', { projectId: 'project', taskId: 't-1', reportRevision: 3n, decision: 'return', returnNote },
      sent.authorization) as BufferSource);
  expect(await verifies('Önce testi yaz.')).toBe(true);
  expect(await verifies('Önce testi yaz')).toBe(false);
  expect(await verifies(undefined)).toBe(false);
});

it('signs the chosen revision and decision with a fresh device authorization', async () => {
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const device = { id: 'web-1', keys, publicKeyHex: '' };
  const writer = 'laptop';
  const review = { projectId: 'project', taskId: 't-1', reportRevision: 7n, decision: 'accept' } as const;
  const authorization = await signLocalReview(device, writer, review);
  expect(authorization.nonce).toMatch(/^[a-f0-9]{32}$/);
  expect(authorization.expiresAtMs).toBeGreaterThan(Date.now());
  const verifies = (bytes: Uint8Array) => crypto.subtle.verify(
    { name: 'ECDSA', hash: 'SHA-256' }, keys.publicKey,
    authorization.signature as BufferSource, bytes as BufferSource,
  );
  expect(await verifies(localReviewMessage(writer, review, authorization))).toBe(true);
  expect(await verifies(localReviewMessage(writer, { ...review, decision: 'return' }, authorization))).toBe(false);
});

it('re-signs a grant retry with the exact report revision and a different nonce', async () => {
  const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
  const device = { id: 'web-1', keys, publicKeyHex: '' };
  const reportRevision = Long.fromString('9007199254740993', true);
  const request = { projectId: 'project', taskId: 't-1', reportRevision, decision: agora.v1.TaskReviewDecision.TASK_REVIEW_DECISION_RETURN };
  const sent = await authorizeLocalReview(device, 'laptop', request);
  const retried = await authorizeLocalReview(device, 'laptop', sent);
  expect(retried.authorization.nonce).not.toBe(sent.authorization.nonce);
  expect(retried.reportRevision?.toString()).toBe('9007199254740993');
  const message = localReviewMessage('laptop', { ...request, decision: 'return', reportRevision: 9007199254740993n }, retried.authorization);
  expect(await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, keys.publicKey,
    retried.authorization.signature as BufferSource, message as BufferSource)).toBe(true);
  await expect(authorizeLocalReview(device, 'laptop', { ...request, reportRevision: Long.UZERO })).rejects.toThrow('task.review_stale');
});
