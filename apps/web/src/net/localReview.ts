import { toHex, type Device } from './approval';
import { agora } from '../gen/agora.js';

interface LocalReviewDecision {
  projectId: string;
  taskId: string;
  reportRevision: bigint;
  decision: 'accept' | 'return';
  /** ADR-0125 Amendment E: the person's words with a Return. With words the bytes are v2 and end with them; without, v1 as before. */
  returnNote?: string;
}

interface ReviewAuthorization {
  deviceId: string;
  nonce: string;
  expiresAtMs: number;
}

/** ADR-0125 Amendment A, and Amendment E for a Return with words. Keep report revisions exact across the full uint64 range. Each
 * field's length is its UTF-8 bytes, as the node counts them. */
export function localReviewMessage(writer: string, request: LocalReviewDecision, authorization: ReviewAuthorization): Uint8Array {
  const enc = new TextEncoder();
  const note = request.returnNote ?? '';
  const fields = [writer, request.projectId, request.taskId, String(request.reportRevision), request.decision,
    authorization.deviceId, authorization.nonce, String(authorization.expiresAtMs)];
  if (note) fields.push(note);
  const body = fields.map((field) => `${enc.encode(field).length}:${field}`).join('');
  return enc.encode(`agora-local-task-review-${note ? 'v2' : 'v1'}\0${body}`);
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
  const returnNote = request.returnNote ?? '';
  const decisions = agora.v1.TaskReviewDecision;
  const decision = request.decision === decisions.TASK_REVIEW_DECISION_ACCEPT ? 'accept'
    : request.decision === decisions.TASK_REVIEW_DECISION_RETURN ? 'return' : undefined;
  const revision = BigInt(reportRevision?.toString() ?? '0');
  if (!projectId || !taskId || revision <= 0n || !decision) throw new Error('task.review_stale');
  const authorization = await signLocalReview(device, writer, { projectId, taskId, reportRevision: revision, decision, returnNote });
  return { ...request, authorization };
}
