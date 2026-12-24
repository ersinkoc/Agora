// ADR-0086 Amendment E (t-3558 S3b): automatic take-over, on the owner's Machines place. The owner lists the machines allowed to take
// over (a standby permission given, never the hub's own machine) in order, each one able to take over or only voting, and how long the
// permission lasts; this device signs the hub's next record with that list (a second signature over it), only on the owner's click, and
// the hub checks it (docs/specs/protocol.md "The takeover part"). Shown only while the hub states `hub.auto_takeover.v1`. Pure but for
// the one access the window registers (`useRegisterAutoTakeover`).

import { useEffect, useSyncExternalStore } from 'react';
import type { agora } from '../gen/agora.js';
import type { Device } from './approval';
import { signHubRecord, type HubRecord } from './hubRecord';
import type { CommandBody } from './live';
import { answerLost } from './requestKey';
import type { MachineModel } from './view';

export const AUTO_TAKEOVER_CAPABILITY = 'hub.auto_takeover.v1';
/** The fewest machines on the list: with the hub's own, three, so a majority survives one lost machine. */
export const MIN_LISTED = 2;
/** How long the owner may allow it, in days, as offered; the hub takes at most 90. */
export const DURATIONS_DAYS = [7, 30] as const;
const DAY_MS = 86_400_000;

/** One machine on the list: may it take over, or does it only vote. */
export interface Listed { nodeId: string; candidate: boolean }

/** The list in the record in force, as the window reads it: on until its end, or off (none, too short, or ended). The hub checked
 * its signature when it took it. */
export interface AutoTakeoverState { on: boolean; members: Listed[]; untilMs: number }

export function autoTakeoverState(r: HubRecord | null | undefined, nowMs: number): AutoTakeoverState {
  const members = (r?.takeoverMembers ?? []).map((m) => ({ nodeId: m.nodeId ?? '', candidate: !!m.candidate }));
  const untilMs = Number(r?.autoTakeoverUntilMs ?? 0);
  const signed = (r?.takeoverSignature?.length ?? 0) === 64;
  return { on: signed && members.length >= MIN_LISTED && untilMs > nowMs && !!r?.takeoverHubNodeId, members, untilMs };
}

/** Whether a machine runs Windows (or says no system): it may only vote until Windows builds are signed (ADR-0077). */
export const onlyVotes = (m: Pick<MachineModel, 'os'>): boolean => !m.os || m.os.toLowerCase() === 'windows';

/** The machines that may be listed: allowed to take over (a standby permission given), and not the one this Agora runs on. */
export function listable(machines: readonly MachineModel[]): MachineModel[] {
  return machines.filter((m) => !m.hubLocal && m.takeOver?.allowed);
}

/** The hub's draft with the owner's list (in order) and end set, the hub's own machine named; `null` takes the list off. */
export function withList(draft: HubRecord, hubNode: string, list: readonly Listed[] | null, untilMs: number): HubRecord {
  if (!list) return { ...draft, takeoverMembers: [], autoTakeoverUntilMs: 0, takeoverHubNodeId: '', takeoverSignature: new Uint8Array() };
  return {
    ...draft,
    takeoverHubNodeId: hubNode,
    takeoverMembers: list.map((m) => ({ nodeId: m.nodeId, candidate: m.candidate })),
    autoTakeoverUntilMs: untilMs,
    takeoverSignature: new Uint8Array(),
  };
}

/** The words for a change the hub refused, by its code and the field it named. */
export function autoTakeoverFailureKey(code: string | undefined, field?: string): string {
  if (code === 'hub.record_invalid') {
    switch (field) {
      case 'takeover_member_standby': return 'auto-takeover-failed-standby';
      case 'takeover_member_windows': return 'auto-takeover-failed-windows';
      case 'takeover_members': return 'auto-takeover-failed-members';
      case 'takeover_hub_node_id': return 'auto-takeover-failed-hub';
      default: return 'auto-takeover-failed';
    }
  }
  switch (code) {
    case 'hub.record_untrusted': return 'hub-record-failed-untrusted';
    case 'hub.record_stale':
    case 'hub.record_conflict': return 'hub-record-failed-changed';
    default: return 'auto-takeover-failed';
  }
}

/** What the owner's window can do: set the list for `days` from now, or take it off (`null`); resolves to `undefined` when the hub
 * took it, else the words for a refusal or a missing answer. */
export interface AutoTakeoverAccess { set(list: readonly Listed[] | null, days: number): Promise<string | undefined> }

type Command = (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;

/** Draft, add the list, sign with `device` (both signatures), publish: the one way the window changes it. */
export function autoTakeoverAccess(command: Command, device: Device, hubNode: () => string | undefined, now: () => number = Date.now): AutoTakeoverAccess {
  return {
    async set(list, days) {
      const node = hubNode();
      if (list && !node) return 'auto-takeover-failed-hub';
      let publishing = false;
      try {
        const ok = await command('', { hubRecordDraft: {} });
        const draft = ok.hubRecordDraft?.record;
        if (!draft) return 'auto-takeover-failed';
        const at = now();
        const record = await signHubRecord(device, withList(draft, node ?? '', list, at + days * DAY_MS), at);
        publishing = true;
        await command('', { hubRecordPublish: { record } });
        return undefined;
      } catch (e) {
        const err = (e ?? {}) as { code?: string; unanswered?: boolean; params?: Record<string, unknown> };
        // The draft changes nothing. After publish the owner's snapshot or HubRecordPublished updates the strip.
        if (publishing && answerLost(err)) return 'auto-takeover-unanswered';
        const field = err.params?.field;
        return autoTakeoverFailureKey(err.code, typeof field === 'string' ? field : undefined);
      }
    },
  };
}

// The window's one access and the record in force, registered by the app for the owner of the whole hub while the hub states the
// capability; absent otherwise.
export interface AutoTakeoverHost { access: AutoTakeoverAccess; record?: HubRecord }
let current: AutoTakeoverHost | undefined;
const listeners = new Set<() => void>();
export function setAutoTakeoverHost(h: AutoTakeoverHost | undefined): void {
  current = h;
  for (const l of [...listeners]) l();
}
const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };
export const useAutoTakeover = (): AutoTakeoverHost | undefined => useSyncExternalStore(subscribe, () => current, () => current);

/** The app's one line: registers the access, with the record in force, while this window is the owner's with a device key and the
 * hub states the capability. `hubNode`: the machine this Agora runs on, read when the owner presses. */
export function useRegisterAutoTakeover(command: Command | undefined, device: Device | undefined, allowed: boolean, hubNode: () => string | undefined, record: HubRecord | undefined): void {
  const key = record ? `${String(record.epoch ?? 0)}/${String(record.serial ?? 0)}` : '';
  useEffect(() => {
    if (!command || !device || !allowed) return undefined;
    setAutoTakeoverHost({ access: autoTakeoverAccess(command, device, hubNode), record });
    return () => setAutoTakeoverHost(undefined);
  }, [command, device, allowed, key]); // eslint-disable-line react-hooks/exhaustive-deps
}
