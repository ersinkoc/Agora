import type { agora } from '../gen/agora.js';
import type { Device } from './approval';
import { hubNow } from './hubClock';

type ClipboardOperation = Omit<agora.v1.IClipboardCommand, 'proof' | 'challenge'>;
type Send = (command: { clipboard: agora.v1.IClipboardCommand }) => Promise<agora.v1.ICommandOk>;
type Integer = Parameters<typeof BigInt>[0] | { toString(): string };

const enc = new TextEncoder();
const DOMAIN = enc.encode('agora.clipboard.v1\0');

function integer(value: Integer | null | undefined, width: 4 | 8): Uint8Array {
  const bytes = new Uint8Array(width);
  const view = new DataView(bytes.buffer);
  if (width === 8) view.setBigUint64(0, BigInt(value?.toString() ?? '0'));
  else view.setUint32(0, Number(value ?? 0));
  return bytes;
}

/** Device-signed bytes for the clipboard protocol. The proof's signature is deliberately excluded. */
export function clipboardSignedBytes(command: agora.v1.IClipboardCommand): Uint8Array {
  const proof = command.proof;
  if (proof?.audience?.length !== 32 || proof.nonce?.length !== 16 || !proof.deviceId) throw new TypeError('clipboard proof');
  const pieces: Uint8Array[] = [DOMAIN];
  const field = (value: Uint8Array | string | null | undefined) => {
    const data = typeof value === 'string' ? enc.encode(value) : value ?? new Uint8Array();
    pieces.push(integer(data.length, 4), data);
  };
  field(proof.audience);
  field(proof.deviceId);
  pieces.push(integer(proof.issuedAtMs, 8));
  field(proof.nonce);
  const tag = (value: number) => pieces.push(Uint8Array.of(value));

  if (command.enroll) {
    tag(2);
    field(command.enroll.encryptionPublicKey);
  } else if (command.approve) {
    tag(3);
    field(command.approve.deviceId);
    field(command.approve.encryptionPublicKey);
  } else if (command.devices) {
    tag(4);
  } else if (command.put) {
    const put = command.put;
    tag(5);
    field(put.itemId);
    pieces.push(integer(put.expectedMembershipRevision, 8), integer(put.expectedClearGeneration, 8));
    field(put.sealedPreview);
    field(put.sealedBody);
    // Device ids are ASCII. Use byte order rather than the window's locale collation.
    const recipients = [...put.recipients ?? []].sort((a, b) => a.deviceId! < b.deviceId! ? -1 : a.deviceId === b.deviceId ? 0 : 1);
    if (new Set(recipients.map((recipient) => recipient.deviceId)).size !== recipients.length) throw new TypeError('clipboard recipients');
    pieces.push(integer(recipients.length, 4));
    for (const recipient of recipients) {
      field(recipient.deviceId);
      field(recipient.sealedKey);
    }
  } else if (command.list) {
    tag(6);
  } else if (command.take) {
    tag(7);
    field(command.take.itemId);
  } else if (command.clear) {
    tag(8);
  } else if (command.revoke) {
    tag(9);
    field(command.revoke.deviceId);
  } else if (command.remove) {
    // ADR-0164 Amendment B: one item off every device.
    tag(11);
    field(command.remove.itemId);
  } else {
    throw new TypeError('clipboard operation');
  }

  const result = new Uint8Array(pieces.reduce((length, part) => length + part.length, 0));
  let offset = 0;
  for (const part of pieces) {
    result.set(part, offset);
    offset += part.length;
  }
  return result;
}

/** One connection and one signed-in device. Changes of session construct a fresh transport. */
export function clipboardTransport(send: Send, device: Device) {
  return async (operation: ClipboardOperation): Promise<agora.v1.IClipboardResult | undefined> => {
    const challenge = (await send({ clipboard: { challenge: {} } })).clipboard?.challenge;
    if (challenge?.audience?.length !== 32) throw new TypeError('clipboard audience');
    const proof: agora.v1.IClipboardProof = {
      deviceId: device.id,
      issuedAtMs: hubNow(),
      audience: challenge.audience,
      nonce: crypto.getRandomValues(new Uint8Array(16)),
    };
    const command = { ...operation, proof };
    proof.signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey,
      clipboardSignedBytes(command) as BufferSource));
    return (await send({ clipboard: command })).clipboard ?? undefined;
  };
}
