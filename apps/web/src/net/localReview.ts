import { toHex, type Device } from './approval';
import { agora } from '../gen/agora.js';

interface LocalReviewDecision {
  projectId: string;
  taskId: string;
  reportRevision: bigint;
  decision: 'accept' | 'return';
}

interface ReviewAuthorization {
  deviceId: string;
  nonce: string;
  expiresAtMs: number;
}

/** ADR-0125 Amendment A. Keep report revisions exact across the full uint64 range. */
export function localReviewMessage(writer: string, request: LocalReviewDecision, authorization: ReviewAuthorization): Uint8Array {
  const enc = new TextEncoder();
  const body = [writer, request.projectId, request.taskId, String(request.reportRevision), request.decision,
    authorization.deviceId, authorization.nonce, String(authorization.expiresAtMs)]
    .map((field) => `${enc.encode(field).length}:${field}`).join('');
  return enc.encode(`agora-local-task-review-v1\0${body}`);
}

export async function signLocalReview(device: Device, writer: string, request: LocalReviewDecision) {
  const authorization = {
    deviceId: device.id,
    nonce: toHex(crypto.getRandomValues(new Uint8Array(16))),
    expiresAtMs: Date.now() + 120_000,
  };
  const message = localReviewMessage(writer, request, authorization);
  const signature = new Uint8Array(await crypto.subtle.sign(
    { name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource,
  ));
  return { ...authorization, signature };
}

export async function authorizeLocalReview(device: Device, writer: string, request: agora.v1.LocalTaskReviewDecide.$Properties) {
  const { projectId, taskId, reportRevision } = request;
  const decisions = agora.v1.TaskReviewDecision;
  const decision = request.decision === decisions.TASK_REVIEW_DECISION_ACCEPT ? 'accept'
    : request.decision === decisions.TASK_REVIEW_DECISION_RETURN ? 'return' : undefined;
  const revision = BigInt(reportRevision?.toString() ?? '0');
  if (!projectId || !taskId || revision <= 0n || !decision) throw new Error('task.review_stale');
  const authorization = await signLocalReview(device, writer, { projectId, taskId, reportRevision: revision, decision });
  return { ...request, authorization };
}
