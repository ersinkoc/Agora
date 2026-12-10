import { describe, expect, it } from 'vitest';
import vectors from '../../../../schema/fixtures/signing/hub-record-v1.json';
import takeoverVectors from '../../../../schema/fixtures/signing/hub-record-takeover-v1.json';
import { thisDevice, toHex, type KeyStore } from './approval';
import { applyEvent, emptyView, fromSnapshot } from './view';
import { caFingerprintText, hasTakeoverPart, hubRecordFailureKey, hubRecordHash, hubRecordMessage, hubRecordTakeoverHash, hubRecordTakeoverMessage, recordToOffer, sameRecord, signHubRecord, takeoverUntil, type HubRecord } from './hubRecord';

function memoryStore(): KeyStore {
  let saved: Awaited<ReturnType<KeyStore['load']>>;
  return { load: async () => saved, save: async (d) => { saved = d; } };
}

const record = (c: (typeof vectors.cases)[number]): HubRecord => ({
  groupId: c.group_id, epoch: c.epoch, serial: c.serial, hubName: c.hub_name, addresses: c.addresses, caFingerprint: c.ca_fingerprint,
  previousRecordHash: c.previous_record_hash, issuedAtMs: c.issued_at_ms, signerDeviceId: c.signer_device_id,
});

describe('the hub record (ADR-0086 step 2)', () => {
  it('signs the bytes the hub and the machines check, and hashes them as they do', async () => {
    for (const c of vectors.cases) {
      expect(toHex(hubRecordMessage(record(c))), c.name).toBe(c.signed_hex);
      expect(await hubRecordHash(record(c)), c.name).toBe(c.hash);
    }
  });

  it('signs a draft with this device, at the given time, and nothing else of the draft changes', async () => {
    const me = await thisDevice(memoryStore());
    const draft: HubRecord = { ...record(vectors.cases[0]!), issuedAtMs: 1, signerDeviceId: '', caCertPem: '-----BEGIN CERTIFICATE-----' };
    const signed = await signHubRecord(me, draft, 1_700_000_000_123);
    expect(signed.signerDeviceId).toBe(me.id);
    expect(signed.issuedAtMs).toBe(1_700_000_000_123);
    expect(signed.caCertPem).toBe(draft.caCertPem);
    expect(signed.signature?.length).toBe(64);
    const ok = await crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, me.keys.publicKey, signed.signature as BufferSource, hubRecordMessage(signed) as BufferSource);
    expect(ok).toBe(true);
  });

  it('signs the takeover part\'s bytes the hub and the machines check, and hashes them as a vote names them (ADR-0086 Amendment E)', async () => {
    for (const c of takeoverVectors.cases) {
      const r: HubRecord = {
        groupId: c.group_id, epoch: c.epoch, serial: c.serial, hubName: c.hub_name, addresses: c.addresses, caFingerprint: c.ca_fingerprint,
        previousRecordHash: c.previous_record_hash, issuedAtMs: c.issued_at_ms, signerDeviceId: c.signer_device_id,
        takeoverHubNodeId: c.takeover_hub_node_id, takeoverMembers: c.takeover_members.map((m) => ({ nodeId: m.node_id, candidate: m.candidate })),
        autoTakeoverUntilMs: c.auto_takeover_until_ms,
      };
      expect(toHex(hubRecordMessage(r)), c.name).toBe(c.v1_signed_hex);
      expect(toHex(hubRecordTakeoverMessage(r)), c.name).toBe(c.signed_hex);
      expect(await hubRecordTakeoverHash(r), c.name).toBe(c.record_hash);
    }
  });

  it('signs a takeover part the draft carries with the same device, and leaves a record without one unsigned for it', async () => {
    const me = await thisDevice(memoryStore());
    const verify = (sig: Uint8Array | null | undefined, bytes: Uint8Array) => crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, me.keys.publicKey, sig as BufferSource, bytes as BufferSource);
    const plain = await signHubRecord(me, record(vectors.cases[0]!), 5);
    expect(hasTakeoverPart(plain)).toBe(false);
    expect(takeoverUntil(plain)).toBeUndefined();
    expect(plain.takeoverSignature?.length ?? 0).toBe(0);
    const carried: HubRecord = {
      ...record(vectors.cases[0]!), takeoverHubNodeId: 'node-blackview', autoTakeoverUntilMs: 1_800_000_000_000,
      takeoverMembers: [{ nodeId: 'node-gmktec', candidate: true }, { nodeId: 'node-white', candidate: false }],
      // A signature of an earlier record is never kept.
      takeoverSignature: new Uint8Array(64),
    };
    expect(takeoverUntil(carried)).toBe(1_800_000_000_000);
    const signed = await signHubRecord(me, carried, 6);
    expect(signed.takeoverSignature?.length).toBe(64);
    expect(await verify(signed.signature, hubRecordMessage(signed))).toBe(true);
    expect(await verify(signed.takeoverSignature, hubRecordTakeoverMessage(signed))).toBe(true);
    // The part covers the record's own bytes: the same list under another record does not verify.
    expect(await verify(signed.takeoverSignature, hubRecordTakeoverMessage({ ...signed, serial: 9 }))).toBe(false);
  });

  it('refuses to sign a draft whose CA fingerprint is not 64 hex digits', async () => {
    const me = await thisDevice(memoryStore());
    await expect(signHubRecord(me, { ...record(vectors.cases[0]!), caFingerprint: 'ab' }, 1)).rejects.toThrow();
  });

  it('asks again only when the draft says something new: another name, address, order, CA or epoch', () => {
    const now = record(vectors.cases[0]!);
    const next = { ...now, serial: 2, issuedAtMs: 5, previousRecordHash: 'x' };
    expect(sameRecord(next, now)).toBe(true);
    expect(sameRecord(next, undefined)).toBe(false);
    expect(sameRecord({ ...next, addresses: [...(now.addresses ?? [])].reverse() }, now)).toBe(false);
    expect(sameRecord({ ...next, addresses: ['192.168.1.21:7443'] }, now)).toBe(false);
    expect(sameRecord({ ...next, hubName: 'mac' }, now)).toBe(false);
    expect(sameRecord({ ...next, caFingerprint: 'ab' }, now)).toBe(false);
    expect(sameRecord({ ...next, epoch: 2 }, now)).toBe(false);
  });

  // t-5296: an Agora that listens on this computer only drafts a record with no address (a record never carries a loopback one):
  // there is nothing to confirm, so no card. Once it listens on the network, the draft names its addresses and the card comes.
  it('offers a draft only when it names an address, and only one not confirmed or put off', () => {
    const now = record(vectors.cases[0]!);
    const loopback = { ...now, addresses: [] };
    expect(recordToOffer(loopback, undefined, false)).toBeUndefined();
    expect(recordToOffer({ ...now, addresses: undefined }, undefined, false)).toBeUndefined();
    const lan = { ...now, addresses: ['blackview.local:7443', '192.168.1.20:7443'] };
    expect(recordToOffer(lan, undefined, false)).toBe(lan);
    expect(recordToOffer(lan, lan, false)).toBeUndefined();
    expect(recordToOffer(lan, undefined, true)).toBeUndefined();
    // Back on loopback with a record in force: nothing is offered, and the record in force stays as it was.
    expect(recordToOffer(loopback, lan, false)).toBeUndefined();
  });

  it('shows the CA fingerprint as `agora hub fingerprint` prints it, and names each refusal', () => {
    expect(caFingerprintText('9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08')).toBe('9F:86:D0:81:88:4C:7D:65:9A:2F:EA:A0:C5:5A:D0:15:A3:BF:4F:1B:2B:0B:82:2C:D1:5D:6C:15:B0:F0:0A:08');
    for (const bad of ['9f86d0818a', undefined, '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08'.toUpperCase(), '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a080', `9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08`.replace('9', '\u0669')]) expect(caFingerprintText(bad)).toBeUndefined();
    expect(hubRecordFailureKey('hub.record_untrusted')).toBe('hub-record-failed-untrusted');
    expect(hubRecordFailureKey('hub.record_stale')).toBe('hub-record-failed-changed');
    expect(hubRecordFailureKey('hub.record_conflict')).toBe('hub-record-failed-changed');
    expect(hubRecordFailureKey('auth.forbidden')).toBe('hub-record-failed');
  });

  it('keeps the record in force from the snapshot and from what the hub publishes, never from a machine', () => {
    const first = record(vectors.cases[0]!);
    const v = fromSnapshot({ pos: 3, hubRecord: first });
    expect(v.hubRecord?.serial).toBe(1);
    const second = record(vectors.cases[1]!);
    applyEvent(v, 4, { producerId: 'laptop', body: 'hubRecordPublished', hubRecordPublished: { record: { ...second, hubName: 'evil' } } } as never);
    expect(v.hubRecord?.hubName).toBe('blackview');
    applyEvent(v, 5, { producerId: 'hub', body: 'hubRecordPublished', hubRecordPublished: { record: second } } as never);
    expect(v.hubRecord?.serial).toBe(2);
    expect(emptyView().hubRecord).toBeUndefined();
  });
});
