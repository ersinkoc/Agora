// ADR-0086 Amendment B (t-947): "Let this machine take over" on the owner's machine card. The hub drafts the permission (its group, the
// next number for the machine, its time); this device signs it with its key, only when the owner confirms; the hub checks it and keeps it
// (docs/specs/protocol.md "The standby grant"). The signed bytes are the hub's (agora_protocol::standby_grant); vectors:
// schema/fixtures/standby-grant/signing-v1.json. Pure but for the one access the window registers (`useRegisterTakeOver`).

import { useEffect, useSyncExternalStore } from 'react';
import type { agora } from '../gen/agora.js';
import type { Device } from './approval';
import type { CommandBody } from './live';
import { answerLost } from './requestKey';

export type StandbyGrant = agora.v1.IStandbyGrant;

/** A machine's permission as the owner's window knows it (`NodeSnapshot.standby_grant`, `StandbyGrantChanged`): given or taken back,
 * its number and the device that signed it. */
export interface TakeOver { allowed: boolean; serial: number; signer: string }

const enc = new TextEncoder();

function field(out: number[], x: string) {
  const b = enc.encode(x);
  out.push(...enc.encode(`${b.length}:`), ...b);
}

// A uint64 as its decimal digits (protobufjs gives a number or a Long; both print as decimal).
const decimal = (x: unknown): string => String(x ?? 0);

/** The bytes an owner's device signs: `agora-standby-grant-v1\0` and each field as its byte length, `:`, the bytes; `allowed` as 1 or 0. */
export function standbyGrantMessage(g: StandbyGrant): Uint8Array {
  const out = [...enc.encode('agora-standby-grant-v1'), 0];
  field(out, g.groupId ?? '');
  field(out, g.nodeId ?? '');
  field(out, g.allowed ? '1' : '0');
  field(out, decimal(g.serial));
  field(out, decimal(g.issuedAtMs));
  field(out, g.signerDeviceId ?? '');
  return Uint8Array.from(out);
}

/** The hub's draft signed by this device: its id set, then the ES256 signature (64 bytes) over the bytes. Nothing else of the draft
 * changes (the hub checks the number; the time is shown only). */
export async function signStandbyGrant(device: Device, draft: StandbyGrant, subtle: SubtleCrypto = crypto.subtle): Promise<StandbyGrant> {
  const g: StandbyGrant = { ...draft, signerDeviceId: device.id, signature: new Uint8Array() };
  const signature = new Uint8Array(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, standbyGrantMessage(g) as BufferSource));
  return { ...g, signature };
}

/** A machine's permission from what the hub sent; `undefined` for none or one that names another machine. */
export function takeOverOf(nodeId: string, g: StandbyGrant | null | undefined): TakeOver | undefined {
  if (!g || (g.nodeId ?? '') !== nodeId) return undefined;
  return { allowed: !!g.allowed, serial: Number(g.serial ?? 0), signer: g.signerDeviceId ?? '' };
}

/** The words for a change the hub refused, by its code. */
export function takeOverFailureKey(code: string | undefined): string {
  switch (code) {
    case 'hub.standby_untrusted': return 'take-over-failed-untrusted';
    case 'hub.standby_stale': return 'take-over-failed-changed';
    case 'hub.standby_unknown_machine': return 'take-over-failed-unknown';
    case 'auth.forbidden': return 'take-over-failed-forbidden';
    default: return 'take-over-failed';
  }
}

/** What the owner's window can do: give or take back a machine's permission; resolves to `undefined` when the hub took it, else its
 * refusal's code, or `{ unanswered: true }` (F519017) when the signed permission was sent and no answer came: it may be in force. */
export type TakeOverFailure = string | { unanswered: true };
export interface TakeOverAccess { set(nodeId: string, allowed: boolean): Promise<TakeOverFailure | undefined> }

type Command = (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;

/** Draft, sign with `device`, set: the one way the window changes a permission. */
export function takeOverAccess(command: Command, device: Device): TakeOverAccess {
  return {
    async set(nodeId, allowed) {
      // Only a lost answer to the signed set may have changed anything; one to the draft changed nothing.
      let sent = false;
      try {
        const ok = await command('', { standbyGrantDraft: { nodeId, allowed } });
        const draft = ok.standbyGrantDraft?.grant;
        if (!draft || (draft.nodeId ?? '') !== nodeId || !!draft.allowed !== allowed) return 'protocol.invalid_message';
        const grant = await signStandbyGrant(device, draft);
        sent = true;
        await command('', { standbyGrantSet: { grant } });
        return undefined;
      } catch (e) {
        const err = (e ?? {}) as { code?: string; unanswered?: boolean };
        if (sent && answerLost(err)) return { unanswered: true };
        return err.code ?? 'hub.unreachable';
      }
    },
  };
}

// The window's one access, registered by the app for the owner of the whole hub (with this device's key); absent otherwise.
let current: TakeOverAccess | undefined;
const listeners = new Set<() => void>();
export function setTakeOverAccess(a: TakeOverAccess | undefined): void {
  current = a;
  for (const l of [...listeners]) l();
}
const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };
export const useTakeOverAccess = (): TakeOverAccess | undefined => useSyncExternalStore(subscribe, () => current, () => current);

/** The development page's demo window (no hub): the change is shown and confirmed, and nothing is sent. Never in a built app. */
const demoAccess: TakeOverAccess = { set: () => new Promise((done) => { setTimeout(() => done(undefined), 300); }) };

/** The app's one line: registers the access while this window is the owner's with a device key and a hub to ask (`demo`: the
 * development page's window without a hub, which gets one that sends nothing). */
export function useRegisterTakeOver(command: Command | undefined, device: Device | undefined, owner: boolean, demo = false): void {
  useEffect(() => {
    const access = command && device && owner ? takeOverAccess(command, device) : demo && import.meta.env.DEV ? demoAccess : undefined;
    if (!access) return undefined;
    setTakeOverAccess(access);
    return () => setTakeOverAccess(undefined);
  }, [command, device, owner, demo]);
}
