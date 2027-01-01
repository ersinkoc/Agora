// ADR-0086 step 2 (M3.9): the hub record, the owner's signed statement of where their Agora is (its name, the addresses it serves on,
// its certificate authority). The hub drafts it; the owner's window shows the draft once as a card and signs it with this device's key on
// Confirm, never silently; the hub checks it and offers it to the machines, which check the signature themselves.
// The signed bytes are the node's and the hub's (agora_protocol::hub_record); vectors: schema/fixtures/signing/hub-record-v1.json.

import type { agora } from '../gen/agora.js';
import { toHex, type Device } from './approval';
import { mayBeDone } from './errorText';

export type HubRecord = agora.v1.IHubRecord;

const enc = new TextEncoder();

function field(out: number[], x: string) {
  const b = enc.encode(x);
  out.push(...enc.encode(`${b.length}:`), ...b);
}

// A uint64 as its decimal digits (protobufjs gives a number or a Long; both print as decimal).
const decimal = (x: unknown): string => String(x ?? 0);

/** The bytes an owner's device signs: `agora-hub-record-v1\0` and each field as its byte length, `:`, the bytes. */
export function hubRecordMessage(r: HubRecord): Uint8Array {
  const out = [...enc.encode('agora-hub-record-v1'), 0];
  field(out, r.groupId ?? '');
  field(out, decimal(r.epoch));
  field(out, decimal(r.serial));
  field(out, r.hubName ?? '');
  const addresses = r.addresses ?? [];
  field(out, String(addresses.length));
  for (const a of addresses) field(out, a);
  field(out, r.caFingerprint ?? '');
  field(out, r.previousRecordHash ?? '');
  field(out, decimal(r.issuedAtMs));
  field(out, r.signerDeviceId ?? '');
  return Uint8Array.from(out);
}

/**
 * ADR-0086 Amendment E (t-3558): the bytes the same device signs a second time for the record's takeover part:
 * `agora-hub-record-takeover-v1\0`, the record's own signed bytes as one field, the hub's machine, the count of members, each member's
 * machine and 1 (may take over) or 0 (only votes) in the owner's order, and the end. Vectors: schema/fixtures/signing/hub-record-takeover-v1.json.
 */
export function hubRecordTakeoverMessage(r: HubRecord): Uint8Array {
  const out = [...enc.encode('agora-hub-record-takeover-v1'), 0];
  const v1 = hubRecordMessage(r);
  out.push(...enc.encode(`${v1.length}:`), ...v1);
  field(out, r.takeoverHubNodeId ?? '');
  const members = r.takeoverMembers ?? [];
  field(out, String(members.length));
  for (const m of members) {
    field(out, m.nodeId ?? '');
    field(out, m.candidate ? '1' : '0');
  }
  field(out, decimal(r.autoTakeoverUntilMs));
  return Uint8Array.from(out);
}

/** The hash a vote names: SHA-256 of the takeover part's signed bytes, lowercase hex. */
export async function hubRecordTakeoverHash(r: HubRecord, subtle: SubtleCrypto = crypto.subtle): Promise<string> {
  return toHex(new Uint8Array(await subtle.digest('SHA-256', hubRecordTakeoverMessage(r) as BufferSource)));
}

/** Whether the record carries a takeover part to sign (the hub's draft carries one in force into the next record). */
export function hasTakeoverPart(r: HubRecord): boolean {
  return (r.takeoverMembers ?? []).length > 0 || !!r.takeoverHubNodeId || Number(r.autoTakeoverUntilMs ?? 0) > 0;
}

/** When a draft's takeover part ends (ms), for the words; `undefined` without one. */
export function takeoverUntil(r: HubRecord): number | undefined {
  return hasTakeoverPart(r) ? Number(r.autoTakeoverUntilMs ?? 0) : undefined;
}

/** The record's hash, which the next record names as its `previous_record_hash`: SHA-256 of the signed bytes, lowercase hex. */
export async function hubRecordHash(r: HubRecord, subtle: SubtleCrypto = crypto.subtle): Promise<string> {
  return toHex(new Uint8Array(await subtle.digest('SHA-256', hubRecordMessage(r) as BufferSource)));
}

/** Whether the draft says what the record in force says: the same Agora, epoch, name, addresses (in order) and CA. Then there is
 * nothing to confirm. */
export function sameRecord(draft: HubRecord, current: HubRecord | null | undefined): boolean {
  if (!current) return false;
  const a = draft.addresses ?? [];
  const b = current.addresses ?? [];
  return (draft.groupId ?? '') === (current.groupId ?? '')
    && decimal(draft.epoch) === decimal(current.epoch)
    && (draft.hubName ?? '') === (current.hubName ?? '')
    && (draft.caFingerprint ?? '') === (current.caFingerprint ?? '')
    && a.length === b.length && a.every((x, i) => x === b[i]);
}

/**
 * The draft the window asks the owner to confirm, if any: one that names an address (t-5296: an Agora that listens on this computer
 * only drafts none, as a record never carries a loopback address, so there is nothing to confirm), says something the record in
 * force does not, and was not put off. On loopback with a record in force, nothing is offered and that record stays as it is.
 */
export function recordToOffer(draft: HubRecord | undefined, current: HubRecord | null | undefined, putOff: boolean): HubRecord | undefined {
  return draft && (draft.addresses ?? []).length > 0 && !sameRecord(draft, current) && !putOff ? draft : undefined;
}

/** Whether the hub's CA fingerprint is what the machines compare: SHA-256, 64 lowercase hex digits. Any other is never signed. */
export function validCaFingerprint(hex: string | null | undefined): hex is string {
  return /^[0-9a-f]{64}$/.test(hex ?? '');
}

/** The CA fingerprint as `agora hub fingerprint` prints it: uppercase hex pairs joined by `:`; `undefined` when it is not one. */
export function caFingerprintText(hex: string | null | undefined): string | undefined {
  return validCaFingerprint(hex) ? hex.toUpperCase().match(/.{2}/g)?.join(':') : undefined;
}

/** The draft signed by this device: its id and the time of signing set, then the ES256 signature (64 bytes) over the bytes. */
export async function signHubRecord(device: Device, draft: HubRecord, nowMs: number, subtle: SubtleCrypto = crypto.subtle): Promise<HubRecord> {
  if (!validCaFingerprint(draft.caFingerprint)) throw new TypeError('invalid CA fingerprint');
  const r: HubRecord = { ...draft, issuedAtMs: nowMs, signerDeviceId: device.id, signature: new Uint8Array(), takeoverSignature: new Uint8Array() };
  const sign = async (bytes: Uint8Array) => new Uint8Array(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, bytes as BufferSource));
  const signature = await sign(hubRecordMessage(r));
  // ADR-0086 Amendment E: a takeover part the record carries is signed by the same device over the same record, never left unsigned
  // (the hub refuses a part without its signature).
  if (!hasTakeoverPart(r)) return { ...r, signature };
  return { ...r, signature, takeoverSignature: await sign(hubRecordTakeoverMessage(r)) };
}

/** The words for a publish the hub refused, by its code. */
/** t-18845: what a confirmation that failed says: unknown where it may have been kept (the card goes by itself then), else the refusal's key. */
export const hubRecordRefusal = (e: unknown): string =>
  (mayBeDone(e) ? 'hub-record-uncertain' : hubRecordFailureKey((e as { code?: string } | undefined)?.code));

export function hubRecordFailureKey(code: string | undefined): string {
  switch (code) {
    case 'hub.record_untrusted': return 'hub-record-failed-untrusted';
    case 'hub.record_stale':
    case 'hub.record_conflict': return 'hub-record-failed-changed';
    default: return 'hub-record-failed';
  }
}
