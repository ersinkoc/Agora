import { toHex, type Device } from './approval';
import { agora } from '../gen/agora.js';

/** ADR-0163 Amendment B: what a person's Mark done or Send to review on a machine's own board binds. */
export interface BoardFinish {
  taskId: string;
  target: 'done' | 'review';
  claimRevision: bigint;
  reason: string;
}

interface FinishAuthorization {
  deviceId: string;
  nonce: string;
  expiresAtMs: number;
}

/** ADR-0163 Amendment B (`agora_protocol::board_finish::signed_message`): the domain, one NUL, then each field as its UTF-8 byte length,
 *  `:`, the field. Keeps claim revisions exact across the full uint64 range. */
export function boardFinishMessage(writer: string, projectId: string, finish: BoardFinish, authorization: FinishAuthorization): Uint8Array {
  const enc = new TextEncoder();
  const body = [writer, projectId, finish.taskId, finish.target, String(finish.claimRevision), finish.reason,
    authorization.deviceId, authorization.nonce, String(authorization.expiresAtMs)]
    .map((field) => `${enc.encode(field).length}:${field}`).join('');
  return enc.encode(`agora-board-finish-v1\0${body}`);
}

/** Signs `finish` on machine `writer`'s board of `projectId` with this window's device: a fresh nonce, valid for two minutes. */
export async function signBoardFinish(device: Device, writer: string, projectId: string, finish: BoardFinish) {
  const authorization = {
    deviceId: device.id,
    nonce: toHex(crypto.getRandomValues(new Uint8Array(16))),
    expiresAtMs: Date.now() + 120_000,
  };
  const message = boardFinishMessage(writer, projectId, finish, authorization);
  const signature = new Uint8Array(await crypto.subtle.sign(
    { name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource,
  ));
  return { ...authorization, signature };
}

/** The `BoardTaskFinish` a window sends to machine `writer`'s own board, signed by `device`. `claimRevision` goes on the wire as the
 *  caller read it (a number or a Long) and is signed as its exact decimal digits. */
export async function signedBoardFinish(device: Device, writer: string, projectId: string, taskId: string, target: 'done' | 'review',
  claimRevision: NonNullable<agora.v1.BoardTaskFinish.$Properties['claimRevision']>, reason: string)
  : Promise<agora.v1.BoardTaskFinish.$Properties> {
  const targets = agora.v1.TaskFinishTarget;
  const finish = { taskId, target, claimRevision: BigInt(claimRevision.toString()), reason };
  return {
    taskId,
    target: target === 'review' ? targets.TASK_FINISH_TARGET_REVIEW : targets.TASK_FINISH_TARGET_DONE,
    claimRevision,
    reason,
    authorization: await signBoardFinish(device, writer, projectId, finish),
  };
}
