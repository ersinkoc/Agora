import { describe, expect, it, vi } from 'vitest';
import Long from 'long';
import vectors from '../../../../schema/fixtures/standby-grant/signing-v1.json';
import webSignature from '../../../../schema/fixtures/standby-grant/web-signature-v1.json';
import { thisDevice, toHex, type KeyStore } from './approval';
import { CommandError } from './live';
import { applyEvent, fromSnapshot, machines } from './view';
import { signStandbyGrant, standbyGrantMessage, takeOverAccess, takeOverFailureKey, takeOverOf, type StandbyGrant } from './standbyGrant';

function memoryStore(): KeyStore {
  let saved: Awaited<ReturnType<KeyStore['load']>>;
  return { load: async () => saved, save: async (d) => { saved = d; } };
}

const grant = (c: (typeof vectors.cases)[number]): StandbyGrant => ({
  groupId: c.group_id, nodeId: c.node_id, allowed: c.allowed, serial: c.serial, issuedAtMs: c.issued_at_ms, signerDeviceId: c.signer_device_id,
});

const verifies = async (key: CryptoKey, g: StandbyGrant) =>
  crypto.subtle.verify({ name: 'ECDSA', hash: 'SHA-256' }, key, g.signature as BufferSource, standbyGrantMessage(g) as BufferSource);

describe('letting a machine take over (ADR-0086 Amendment B, t-947)', () => {
  it('signs the bytes the hub checks (vectors written by hand)', () => {
    for (const c of vectors.cases) expect(toHex(standbyGrantMessage(grant(c))), c.name).toBe(c.signed_hex);
  });

  // agent-113's review: protobufjs gives a uint64 as a Long when it does not fit a number; its decimal digits are what is signed.
  it('signs a number past 2^53, given as a Long, with all its digits', () => {
    const big = Long.fromString('9007199254740993', true);
    const bytes = new TextDecoder().decode(standbyGrantMessage({ groupId: 'g', nodeId: 'n', allowed: true, serial: big, issuedAtMs: Long.fromString('18446744073709551615', true), signerDeviceId: 'd' }));
    expect(bytes).toBe('agora-standby-grant-v1\u00001:g1:n1:116:900719925474099320:184467440737095516151:d');
  });

  // agent-113's review: the window's signature verifies on the hub (crates/agora-hub/tests/standby_web_signature.rs checks the same
  // vector), and here with WebCrypto over the bytes this module makes.
  it('agrees with the hub on a signature made with WebCrypto', async () => {
    const hex = (h: string) => Uint8Array.from(h.match(/../g) ?? [], (b) => parseInt(b, 16));
    const v = webSignature;
    const g: StandbyGrant = { groupId: v.group_id, nodeId: v.node_id, allowed: v.allowed, serial: v.serial, issuedAtMs: v.issued_at_ms, signerDeviceId: v.signer_device_id, signature: hex(v.signature_hex) };
    expect(toHex(standbyGrantMessage(g))).toBe(v.signed_hex);
    const key = await crypto.subtle.importKey('raw', hex(v.public_key_hex), { name: 'ECDSA', namedCurve: 'P-256' }, false, ['verify']);
    expect(await verifies(key, g)).toBe(true);
    expect(await verifies(key, { ...g, serial: 2 })).toBe(false);
  });

  it('signs the hub\'s draft with this device, changing nothing else of it', async () => {
    const me = await thisDevice(memoryStore());
    const draft = grant(vectors.cases[0]!);
    const signed = await signStandbyGrant(me, { ...draft, signerDeviceId: '' });
    expect(signed.signerDeviceId).toBe(me.id);
    expect({ ...signed, signerDeviceId: '', signature: undefined }).toEqual({ ...draft, signerDeviceId: '', signature: undefined });
    expect((signed.signature as Uint8Array).length).toBe(64);
    expect(await verifies(me.keys.publicKey, signed)).toBe(true);
    expect(await verifies(me.keys.publicKey, { ...signed, allowed: false })).toBe(false);
  });

  it('drafts, signs and sets, and says the hub\'s refusal in its own words', async () => {
    const me = await thisDevice(memoryStore());
    const draft = { groupId: '0123456789abcdef0123456789abcdef', nodeId: 'laptop', allowed: true, serial: 3, issuedAtMs: 5 };
    const sent: unknown[] = [];
    const command = vi.fn(async (_node: string, body: Record<string, unknown>) => {
      sent.push(body);
      if ('standbyGrantDraft' in body) return { standbyGrantDraft: { grant: draft } };
      return {};
    });
    expect(await takeOverAccess(command as never, me).set('laptop', true)).toBeUndefined();
    expect(command.mock.calls.map(([node]) => node)).toEqual(['', '']);
    expect(sent[0]).toEqual({ standbyGrantDraft: { nodeId: 'laptop', allowed: true } });
    const set = (sent[1] as { standbyGrantSet: { grant: StandbyGrant } }).standbyGrantSet.grant;
    expect(set.serial).toBe(3);
    expect(await verifies(me.keys.publicKey, set)).toBe(true);
    // A draft for another machine, or the other way round, is never signed.
    const other = vi.fn(async () => ({ standbyGrantDraft: { grant: { ...draft, nodeId: 'build' } } }));
    expect(await takeOverAccess(other as never, me).set('laptop', true)).toBe('protocol.invalid_message');
    expect(other).toHaveBeenCalledTimes(1);
    expect(await takeOverAccess(command as never, me).set('laptop', false)).toBe('protocol.invalid_message');
    const refused = vi.fn(async (_n: string, body: Record<string, unknown>) => {
      if ('standbyGrantDraft' in body) return { standbyGrantDraft: { grant: draft } };
      throw { code: 'hub.standby_stale' };
    });
    expect(await takeOverAccess(refused as never, me).set('laptop', true)).toBe('hub.standby_stale');
    expect(takeOverFailureKey('hub.standby_stale')).toBe('take-over-failed-changed');
    expect(takeOverFailureKey('hub.standby_untrusted')).toBe('take-over-failed-untrusted');
    expect(takeOverFailureKey('something.else')).toBe('take-over-failed');
  });

  it('knows a machine\'s permission from the owner\'s snapshot and from the hub\'s word only', () => {
    const g = { groupId: 'g', nodeId: 'laptop', allowed: true, serial: 1, signerDeviceId: 'browser-1' };
    const v = fromSnapshot({ pos: 1, nodes: [{ nodeId: 'laptop', hostname: 'laptop', online: true, standbyGrant: g }, { nodeId: 'build', hostname: 'build', online: true }] });
    const shown = () => Object.fromEntries(machines(v).map((m) => [m.id, m.takeOver]));
    expect(shown()).toEqual({ laptop: { allowed: true, serial: 1, signer: 'browser-1' }, build: undefined });
    // A machine cannot speak for itself; the hub can.
    applyEvent(v, 2, { producerId: 'build', body: 'standbyGrantChanged', standbyGrantChanged: { grant: { ...g, nodeId: 'build' } } } as never);
    expect(shown().build).toBeUndefined();
    applyEvent(v, 3, { producerId: 'hub', body: 'standbyGrantChanged', standbyGrantChanged: { grant: { ...g, allowed: false, serial: 2 } } } as never);
    expect(shown().laptop).toEqual({ allowed: false, serial: 2, signer: 'browser-1' });
    // It outlives the machine's next start.
    applyEvent(v, 4, { producerId: 'laptop', body: 'nodeOnline', nodeOnline: { nodeId: 'laptop', hostname: 'laptop' } } as never);
    expect(shown().laptop?.serial).toBe(2);
    expect(takeOverOf('laptop', { ...g, nodeId: 'build' })).toBeUndefined();
  });

  // F519017 (t-14047): the signed permission was sent and its answer was lost: it may be in force, so it is not given as a refusal. A
  // lost answer to the draft changed nothing and stays one.
  it('gives a lost answer to the set as unanswered, never one to the draft', async () => {
    const me = await thisDevice(memoryStore());
    const draft = { groupId: '0123456789abcdef0123456789abcdef', nodeId: 'laptop', allowed: true, serial: 3, issuedAtMs: 5 };
    const losing = (at: 'standbyGrantDraft' | 'standbyGrantSet', e: () => unknown) => vi.fn(async (_n: string, body: Record<string, unknown>) => {
      if (at in body) throw e();
      return { standbyGrantDraft: { grant: draft } };
    });
    expect(await takeOverAccess(losing('standbyGrantSet', () => new CommandError('node.offline', {}, true)) as never, me).set('laptop', true))
      .toEqual({ unanswered: true });
    expect(await takeOverAccess(losing('standbyGrantSet', () => new CommandError('node.timeout')) as never, me).set('laptop', true))
      .toEqual({ unanswered: true });
    expect(await takeOverAccess(losing('standbyGrantDraft', () => new CommandError('node.offline', {}, true)) as never, me).set('laptop', true))
      .toBe('node.offline');
    expect(await takeOverAccess(losing('standbyGrantSet', () => new CommandError('hub.standby_stale')) as never, me).set('laptop', true))
      .toBe('hub.standby_stale');
  });
});
