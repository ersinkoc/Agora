import { visible } from './hidden';

// A person's devices (ADR-0061): this browser registers its key and a name with the hub when it signs in; another device of the same
// person that the machines already trust can approve it (an endorsement, signed with that device's key and verified by each machine);
// a trusted device can remove one (a revocation). The hub only carries these; its list of devices is only a list of candidates.
// The signed bytes are the node's (crates/agora-node/src/device_trust.rs); vectors: schema/fixtures/signing/device-trust-v1.json.

import { agora } from '../gen/agora.js';
import { toHex, type Device } from './approval';
import { inDesktopApp } from './desktopNotify';
import { answerLost } from './requestKey';

export type DeviceInfo = agora.v1.IDeviceInfo;

export type DeviceDirectory = agora.v1.DeviceListResult.$Properties;

// Each poll decodes a fresh object. Reuse the old one only when the complete directory
// encodes identically, including order and all registration, endorsement and revocation data.
export function updateDirectory(current: DeviceDirectory, next: DeviceDirectory): DeviceDirectory {
  const unknown = (list: DeviceDirectory) => list.$unknowns?.length || list.devices?.some((d) => d.$unknowns?.length);
  if (unknown(current) || unknown(next)) return next;
  try {
    const left = agora.v1.DeviceListResult.encode(current).finish();
    const right = agora.v1.DeviceListResult.encode(next).finish();
    return left.length === right.length && left.every((byte, i) => byte === right[i]) ? current : next;
  } catch {
    return next;
  }
}

// An endorsement lasts at most this long (the machine renews it each time the device is used there).
export const ENDORSEMENT_MS = 90 * 24 * 60 * 60 * 1000;

const enc = new TextEncoder();

function field(out: number[], x: string) {
  const b = enc.encode(x);
  out.push(...enc.encode(`${b.length}:`), ...b);
}

export interface EndorsementFields {
  deviceId: string;
  publicKey: Uint8Array;
  name: string;
  nodes: string[];
  issuedAtMs: number;
  expiresAtMs: number;
  endorserDeviceId: string;
}

export function endorseMessage(e: EndorsementFields): Uint8Array {
  const out = [...enc.encode('agora-device-endorse-v1'), 0];
  field(out, e.deviceId);
  field(out, toHex(e.publicKey));
  field(out, e.name);
  field(out, String(e.nodes.length));
  for (const n of e.nodes) field(out, n);
  field(out, String(e.issuedAtMs));
  field(out, String(e.expiresAtMs));
  field(out, e.endorserDeviceId);
  return Uint8Array.from(out);
}

export function revokeMessage(deviceId: string, issuedAtMs: number, revokerDeviceId: string): Uint8Array {
  const out = [...enc.encode('agora-device-revoke-v1'), 0];
  field(out, deviceId);
  field(out, String(issuedAtMs));
  field(out, revokerDeviceId);
  return Uint8Array.from(out);
}

export function fromHex(hex: string): Uint8Array {
  if (hex.length % 2 !== 0 || !/^[0-9a-f]*$/i.test(hex)) throw new TypeError('invalid hex');
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return out;
}

// What people compare: the first 12 bytes (96 bits) of the SHA-256 of the 65-byte key, in groups of 4 hex digits joined by `-`.
// Always computed here from the key bytes, never taken from the hub.
export async function fingerprint(publicKey: Uint8Array, subtle: SubtleCrypto = crypto.subtle): Promise<string> {
  const d = toHex(new Uint8Array(await subtle.digest('SHA-256', publicKey as BufferSource)).slice(0, 12));
  return [0, 4, 8, 12, 16, 20].map((i) => d.slice(i, i + 4)).join('-');
}

// Proof of possession (ADR-0061): what this device signs to register itself, and to ask another device to approve it.
export function registerMessage(deviceId: string, name: string, publicKey: Uint8Array, signedAtMs: number): Uint8Array {
  const out = [...enc.encode('agora-device-register-v1'), 0];
  field(out, deviceId);
  field(out, name);
  field(out, toHex(publicKey));
  field(out, String(signedAtMs));
  return Uint8Array.from(out);
}

export function askMessage(deviceId: string, signedAtMs: number): Uint8Array {
  const out = [...enc.encode('agora-device-ask-v1'), 0];
  field(out, deviceId);
  field(out, String(signedAtMs));
  return Uint8Array.from(out);
}

const sign = async (device: Device, m: Uint8Array, subtle: SubtleCrypto) =>
  new Uint8Array(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, m as BufferSource));

export async function signRegistration(device: Device, name: string, nowMs: number, subtle: SubtleCrypto = crypto.subtle): Promise<agora.v1.IDeviceRegister> {
  const publicKey = fromHex(device.publicKeyHex);
  return { deviceId: device.id, name, publicKey, signedAtMs: nowMs, signature: await sign(device, registerMessage(device.id, name, publicKey, nowMs), subtle) };
}

// Did the holder of the device's key register it as listed? The card for a device that asks is shown only then: a hub cannot make up
// a request for a key nobody holds.
export async function registrationVerifies(d: DeviceInfo, subtle: SubtleCrypto = crypto.subtle, retry?: () => void): Promise<boolean> {
  const key = d.publicKey, sig = d.registrationSignature;
  if (!key || key.length !== 65 || !sig || sig.length !== 64 || !d.deviceId) return false;
  try {
    const k = await subtle.importKey('raw', key as BufferSource, { name: 'ECDSA', namedCurve: 'P-256' }, false, ['verify']);
    return await subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, k, sig as BufferSource, registerMessage(d.deviceId, d.name ?? '', key, Number(d.signedAtMs ?? 0)) as BufferSource);
  } catch (error) {
    if (!(error instanceof DOMException && error.name === 'DataError')) retry?.();
    return false;
  }
}

// An unchanged poll no longer restarts this effect. Retry rejected operations on the
// previous cadence, independently of the next directory. A false verdict is final.
export function watchDirectory(mine: DeviceInfo[], device: Device | undefined,
  setPrints: (v: Map<string, string>) => void, setProven: (v: Set<string>) => void) {
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const keys: [string, Uint8Array][] = mine.map((d) => [d.deviceId ?? '', d.publicKey ?? new Uint8Array()]);
  if (device) keys.push([device.id, fromHex(device.publicKeyHex)]);
  const retry = () => {
    if (!stopped && globalThis.crypto?.subtle && timer === undefined) timer = setTimeout(check, 15_000);
  };
  const verdicts = new Map<DeviceInfo, boolean>();
  let printed = false;
  function check() {
    timer = undefined;
    if (!printed) void Promise.all(keys.map(async ([id, k]) => [id, k.length === 65 ? await fingerprint(k) : ''] as const))
      .then((e) => { if (!stopped) { printed = true; setPrints(new Map(e)); } }, retry);
    if (verdicts.size === mine.length && mine.length) return;
    void Promise.all(mine.map(async (d) => {
      if (verdicts.has(d)) return;
      let failed = false;
      const verified = await registrationVerifies(d, crypto.subtle, () => { failed = true; });
      if (failed) retry();
      else verdicts.set(d, verified);
    })).then(() => {
      if (!stopped) setProven(new Set(mine.filter((d) => verdicts.get(d)).map((d) => d.deviceId ?? '').filter(Boolean)));
    }, retry);
  }
  check();
  return () => { stopped = true; clearTimeout(timer); };
}

export async function signAsk(device: Device, nowMs: number, subtle: SubtleCrypto = crypto.subtle): Promise<agora.v1.IDeviceAskApproval> {
  return { deviceId: device.id, signedAtMs: nowMs, signature: await sign(device, askMessage(device.id, nowMs), subtle) };
}

// The name this browser registers under: the browser and the system, as the person would say it ("Firefox on Linux"). The desktop app
// says so: its web view (WebKit on a Mac, WebView2 on Windows) would read as a plain "Browser" or as Edge (t-395).
export function browserName(ua: string = typeof navigator === 'undefined' ? '' : navigator.userAgent, desktop: boolean = inDesktopApp()): string {
  const browser = desktop ? 'Desktop app' : /Edg\//.test(ua) ? 'Edge' : /OPR\//.test(ua) ? 'Opera' : /Firefox\//.test(ua) ? 'Firefox' : /Chrome\//.test(ua) ? 'Chrome' : /Safari\//.test(ua) ? 'Safari' : 'Browser';
  const system = /Android/.test(ua) ? 'Android' : /iPhone|iPad/.test(ua) ? 'iOS' : /Windows/.test(ua) ? 'Windows' : /Mac OS X|Macintosh/.test(ua) ? 'macOS' : /Linux/.test(ua) ? 'Linux' : '';
  return system ? `${browser} · ${system}` : browser;
}

// How a device is shown: its name and the end of its id ("Chrome · Windows · 3f2a"), so two browsers of the same kind on the same
// system can be told apart; its id alone when it has no name.
export function deviceLabel(name: string | null | undefined, id: string): string {
  if (!name) return id;
  const tail = id.slice(id.lastIndexOf('-') + 1).slice(-4);
  return tail ? `${visible(name)} · ${tail}` : visible(name);
}

// Signs, with this device's key, that `target` is the person's too, for `nodes` (empty: every machine of theirs).
export async function signEndorsement(device: Device, target: { deviceId: string; publicKey: Uint8Array; name: string }, nodes: string[], nowMs: number,
  subtle: SubtleCrypto = crypto.subtle): Promise<agora.v1.IDeviceEndorsement> {
  const fields: EndorsementFields = { ...target, nodes, issuedAtMs: nowMs, expiresAtMs: nowMs + ENDORSEMENT_MS, endorserDeviceId: device.id };
  const signature = new Uint8Array(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, endorseMessage(fields) as BufferSource));
  return { ...fields, signature };
}

export async function signRevocation(device: Device, deviceId: string, nowMs: number, subtle: SubtleCrypto = crypto.subtle): Promise<agora.v1.IDeviceRevocation> {
  const signature = new Uint8Array(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, revokeMessage(deviceId, nowMs, device.id) as BufferSource));
  return { deviceId, issuedAtMs: nowMs, revokerDeviceId: device.id, signature };
}

/** t-13635: what a removal that failed with `e` came to. `'lost'`: the link ended or the machine did not answer in time after it was sent, so
 *  it may have been done (the device list says); `false`: it was refused, or never sent. */
export const removeFailure = (e: unknown): false | 'lost' => (answerLost((e ?? {}) as { code?: string; unanswered?: boolean }) ? 'lost' : false);

// The machines that say they trust `deviceId` (each node reports its trusted devices, ADR-0061).
export function trustedBy(trusted: ReadonlyMap<string, readonly string[]> | undefined, deviceId: string): string[] {
  if (!trusted) return [];
  return [...trusted.entries()].filter(([, ids]) => ids.includes(deviceId)).map(([node]) => node).sort();
}

// Whether another device of mine that `node` trusts could approve this one there: then the window offers to ask instead of a command.
export function canBeApprovedOn(trusted: ReadonlyMap<string, readonly string[]> | undefined, node: string, mine: readonly DeviceInfo[], me: string): boolean {
  const ids = trusted?.get(node) ?? [];
  return mine.some((d) => d.deviceId && d.deviceId !== me && !Number(d.revokedMs ?? 0) && ids.includes(d.deviceId));
}

// The person's devices that wait for this one to approve them.
export function waitingForApproval(mine: readonly DeviceInfo[], me: string): DeviceInfo[] {
  return mine.filter((d) => d.deviceId !== me && Number(d.approvalAskedMs ?? 0) > 0 && !Number(d.revokedMs ?? 0));
}
