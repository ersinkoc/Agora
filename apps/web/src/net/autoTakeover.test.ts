import { describe, expect, it } from 'vitest';
import { thisDevice, type KeyStore } from './approval';
import { autoTakeoverAccess, autoTakeoverFailureKey, autoTakeoverState, listable, onlyVotes, withList } from './autoTakeover';
import { hubRecordMessage, hubRecordTakeoverMessage, type HubRecord } from './hubRecord';
import { CommandError } from './live';
import type { MachineModel } from './view';

function memoryStore(): KeyStore {
  let saved: Awaited<ReturnType<KeyStore['load']>>;
  return { load: async () => saved, save: async (d) => { saved = d; } };
}

const NOW = 1_800_000_000_000;
const DAY = 86_400_000;
const FP = '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08';
const machine = (id: string, extra: Partial<MachineModel> = {}): MachineModel =>
  ({ id, name: id, os: 'linux', online: true, agentsRunning: 0, lastSeenMs: NOW, ...extra });

describe('automatic take-over (ADR-0086 Amendment E)', () => {
  it('reads the list in force: on only signed, with two machines or more, a hub machine and an end ahead', () => {
    const on: HubRecord = {
      takeoverHubNodeId: 'blackview', autoTakeoverUntilMs: NOW + DAY, takeoverSignature: new Uint8Array(64),
      takeoverMembers: [{ nodeId: 'gmktec', candidate: true }, { nodeId: 'white' }],
    };
    expect(autoTakeoverState(on, NOW)).toEqual({ on: true, untilMs: NOW + DAY, members: [{ nodeId: 'gmktec', candidate: true }, { nodeId: 'white', candidate: false }] });
    expect(autoTakeoverState(on, NOW + DAY).on).toBe(false);
    expect(autoTakeoverState({ ...on, takeoverSignature: new Uint8Array() }, NOW).on).toBe(false);
    expect(autoTakeoverState({ ...on, takeoverMembers: [{ nodeId: 'gmktec', candidate: true }] }, NOW).on).toBe(false);
    expect(autoTakeoverState({ ...on, takeoverHubNodeId: '' }, NOW).on).toBe(false);
    expect(autoTakeoverState(undefined, NOW)).toEqual({ on: false, members: [], untilMs: 0 });
  });

  it('lists only machines allowed to take over, never the hub\'s own; Windows and an unknown system only vote', () => {
    const allowed = { allowed: true, serial: 1, signer: 'b' };
    const ms = [
      machine('blackview', { hubLocal: true, takeOver: allowed }),
      machine('gmktec', { takeOver: allowed }),
      machine('mac', { takeOver: { ...allowed, allowed: false } }),
      machine('white', { os: 'windows', takeOver: allowed }),
      machine('laptop'),
    ];
    expect(listable(ms).map((m) => m.id)).toEqual(['gmktec', 'white']);
    expect(onlyVotes(machine('w', { os: 'windows' }))).toBe(true);
    expect(onlyVotes(machine('x', { os: '' }))).toBe(true);
    expect(onlyVotes(machine('l'))).toBe(false);
  });

  it('puts the list, the end and the hub\'s machine into the draft, or takes them all off', () => {
    const draft: HubRecord = { serial: 3, takeoverSignature: new Uint8Array(64) };
    const set = withList(draft, 'blackview', [{ nodeId: 'gmktec', candidate: true }, { nodeId: 'white', candidate: false }], NOW + DAY);
    expect(set.takeoverHubNodeId).toBe('blackview');
    expect(set.takeoverMembers).toEqual([{ nodeId: 'gmktec', candidate: true }, { nodeId: 'white', candidate: false }]);
    expect(set.autoTakeoverUntilMs).toBe(NOW + DAY);
    expect(set.takeoverSignature?.length).toBe(0);
    const off = withList({ ...set }, 'blackview', null, 0);
    expect([off.takeoverMembers, off.autoTakeoverUntilMs, off.takeoverHubNodeId]).toEqual([[], 0, '']);
  });

  it('signs both signatures over the hub\'s draft and publishes it; a refusal gives its words', async () => {
    const me = await thisDevice(memoryStore());
    const sent: Array<Record<string, unknown>> = [];
    let refuse: CommandError | undefined;
    const command = async (_node: string, body: Record<string, unknown>) => {
      sent.push(body);
      if (body.hubRecordDraft) return { hubRecordDraft: { record: { groupId: 'g', epoch: 1, serial: 2, hubName: 'b', addresses: ['a:1'], caFingerprint: FP } } };
      if (refuse) throw refuse;
      return {};
    };
    const access = autoTakeoverAccess(command as never, me, () => 'blackview', () => NOW);
    expect(await access.set([{ nodeId: 'gmktec', candidate: true }, { nodeId: 'white', candidate: false }], 7)).toBeUndefined();
    const record = (sent[1]!.hubRecordPublish as { record: HubRecord }).record;
    expect(record.autoTakeoverUntilMs).toBe(NOW + 7 * DAY);
    expect(record.takeoverHubNodeId).toBe('blackview');
    const verify = (sig: Uint8Array | null | undefined, bytes: Uint8Array) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, me.keys.publicKey, sig as BufferSource, bytes as BufferSource);
    expect(await verify(record.signature, hubRecordMessage(record))).toBe(true);
    expect(await verify(record.takeoverSignature, hubRecordTakeoverMessage(record))).toBe(true);
    // Turned off: a new record without a list, signed once.
    expect(await access.set(null, 7)).toBeUndefined();
    const off = (sent[3]!.hubRecordPublish as { record: HubRecord }).record;
    expect(off.takeoverMembers).toEqual([]);
    expect(off.takeoverSignature?.length ?? 0).toBe(0);
    refuse = new CommandError('hub.record_invalid', { field: 'takeover_member_standby' });
    expect(await access.set([{ nodeId: 'gmktec', candidate: true }, { nodeId: 'white', candidate: false }], 7)).toBe('auto-takeover-failed-standby');
    // Without the hub's own machine known, nothing is asked.
    const unknown = autoTakeoverAccess(command as never, me, () => undefined, () => NOW);
    const before = sent.length;
    expect(await unknown.set([{ nodeId: 'gmktec', candidate: true }, { nodeId: 'white', candidate: false }], 7)).toBe('auto-takeover-failed-hub');
    expect(sent.length).toBe(before);
  });

  it.each([true, false])('does not claim a lost publish failed or send it again (off=%s)', async (off) => {
    const me = await thisDevice(memoryStore());
    const asked: string[] = [];
    let loseDraft = false;
    const command = async (_node: string, body: Record<string, unknown>) => {
      asked.push(...Object.keys(body));
      if (body.hubRecordDraft && !loseDraft) {
        return { hubRecordDraft: { record: { groupId: 'g', epoch: 1, serial: 2, hubName: 'b', addresses: ['a:1'], caFingerprint: FP } } };
      }
      throw off ? new CommandError('node.timeout') : new CommandError('node.offline', {}, true);
    };
    const access = autoTakeoverAccess(command as never, me, () => 'hub', () => NOW);
    const list = off ? null : [{ nodeId: 'a', candidate: true }, { nodeId: 'b', candidate: false }];
    expect(await access.set(list, 7)).toBe('auto-takeover-unanswered');
    expect(asked).toEqual(['hubRecordDraft', 'hubRecordPublish']);
    loseDraft = true;
    expect(await access.set(list, 7)).toBe('auto-takeover-failed');
    expect(asked).toEqual(['hubRecordDraft', 'hubRecordPublish', 'hubRecordDraft']);
  });

  it('names each refusal', () => {
    expect(autoTakeoverFailureKey('hub.record_invalid', 'takeover_member_windows')).toBe('auto-takeover-failed-windows');
    expect(autoTakeoverFailureKey('hub.record_invalid', 'takeover_members')).toBe('auto-takeover-failed-members');
    expect(autoTakeoverFailureKey('hub.record_invalid', 'takeover_hub_node_id')).toBe('auto-takeover-failed-hub');
    expect(autoTakeoverFailureKey('hub.record_invalid', 'auto_takeover_until_ms')).toBe('auto-takeover-failed');
    expect(autoTakeoverFailureKey('hub.record_conflict')).toBe('hub-record-failed-changed');
    expect(autoTakeoverFailureKey('hub.record_untrusted')).toBe('hub-record-failed-untrusted');
    expect(autoTakeoverFailureKey('node.offline')).toBe('auto-takeover-failed');
  });
});
