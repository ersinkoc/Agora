// t-6188 step 4: the Clipboard tab's shared part against a hub kept in this test (the real sealing, two devices' keys): what is sent on
// its own and what is not, what is listed, and when nothing is sent at all.
import { beforeEach, describe, expect, it } from 'vitest';
import type { agora } from '../gen/agora.js';
import { toHex } from './approval';
import { generateClipboardDeviceKey, type ClipboardDeviceKey } from './clipboardCrypto';
import { createCopyHistory } from './copyHistory';
import { createSharedClipboard, keyFingerprint } from './sharedClipboard';

type Command = agora.v1.IClipboardCommand;
type Stored = { itemId: Uint8Array; at: number; preview: Uint8Array; body: Uint8Array; keys: Map<string, Uint8Array> };

const NOW = 1_800_000_000_000;

// A hub with two enrolled devices: "mac" (this window) and "phone". Puts are kept with each recipient's wrapped key.
function hub(devices: { id: string; key: ClipboardDeviceKey; enrolled: boolean }[]) {
  const items: Stored[] = [];
  const commands: string[] = [];
  let revision = 1;
  const transport = (as: string) => async (command: Command): Promise<agora.v1.IClipboardResult> => {
    const kind = Object.keys(command).find((k) => (command as Record<string, unknown>)[k]) ?? '';
    commands.push(`${as}:${kind}`);
    if (command.devices) return { devices: { membershipRevision: revision, devices: devices.map((d) => ({ deviceId: d.id, encryptionPublicKey: d.key.publicKeySpki, enrolled: d.enrolled })) } };
    if (command.list) return { list: { clearGeneration: 3, items: items.map((item) => ({ itemId: item.itemId, createdAtMs: item.at, expiresAtMs: item.at + 15 * 60_000, sealedPreview: item.preview, sealedKey: item.keys.get(as) })) } };
    if (command.put) {
      const put = command.put;
      if (Number(put.expectedMembershipRevision) !== revision) throw new Error('clipboard.membership_changed');
      items.unshift({ itemId: put.itemId!, at: NOW, preview: put.sealedPreview!, body: put.sealedBody!, keys: new Map((put.recipients ?? []).map((r) => [r.deviceId!, r.sealedKey!])) });
      return { put: {} };
    }
    if (command.remove) {
      const at = items.findIndex((x) => toHex(x.itemId) === toHex(command.remove!.itemId!));
      if (at >= 0) items.splice(at, 1);
      return { remove: { removed: at >= 0 } };
    }
    if (command.take) {
      const item = items.find((x) => toHex(x.itemId) === toHex(command.take!.itemId!));
      if (!item) throw new Error('clipboard.not_found');
      return { take: { itemId: item.itemId, sealedBody: item.body, sealedKey: item.keys.get(as) } };
    }
    throw new Error(kind);
  };
  return { items, commands, transport, bump: () => { revision++; } };
}

let mac: ClipboardDeviceKey;
let phone: ClipboardDeviceKey;
beforeEach(async () => {
  mac = await generateClipboardDeviceKey();
  phone = await generateClipboardDeviceKey();
});

async function setUp({ pinned = true, enrolled = true, haveKey = true, removes = false } = {}) {
  const net = hub([{ id: 'mac', key: mac, enrolled }, { id: 'phone', key: phone, enrolled: true }]);
  const pins = new Map(pinned ? [['phone', await keyFingerprint(phone.publicKeySpki)]] : []);
  const history = createCopyHistory(() => NOW);
  const memory = new Map<string, string>();
  const storage = { getItem: (k: string) => memory.get(k) ?? null, setItem: (k: string, v: string) => { memory.set(k, v); }, removeItem: (k: string) => { memory.delete(k); } };
  const shared = createSharedClipboard({ readKey: async () => haveKey ? mac : undefined, pin: async (_me, peer) => pins.get(peer), now: () => NOW, storage, history, name: () => 'Safari · macOS' });
  const send = net.transport('mac') as unknown as Parameters<typeof shared.attach>[0];
  shared.attach(send, 'mac', undefined, removes);
  await shared.refresh();
  // The phone's own view of the same hub, to read what the mac sent.
  const fromPhone = createSharedClipboard({ readKey: async () => phone, pin: async () => await keyFingerprint(mac.publicKeySpki), now: () => NOW, storage: { getItem: () => null, setItem: () => {}, removeItem: () => {} }, history: createCopyHistory(), name: () => 'Chrome · Android' });
  fromPhone.attach(net.transport('phone') as unknown as Parameters<typeof shared.attach>[0], 'phone', undefined, removes);
  // The number of timer turns while sealing and sending varies with load. Listen before recording the copy.
  function recordAndWaitForSend(text: string, context?: Parameters<typeof history.record>[1]) {
    return new Promise<void>((resolve) => {
      const unsubscribe = shared.subscribe(() => {
        if (!shared.state().sent.has(text)) return;
        unsubscribe();
        resolve();
      });
      history.record(text, context);
    });
  }
  return { net, history, shared, fromPhone, storage, memory, recordAndWaitForSend };
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
async function until(check: () => boolean) {
  for (let i = 0; i < 200 && !check(); i++) await settle();
}

describe('the shared clipboard of the Clipboard tab', () => {
  it('checks for approval on another device when a read-only visit ends while waiting', async () => {
    const { shared, net } = await setUp({ enrolled: false });
    expect(shared.state().status).toBe('waiting');
    net.commands.length = 0;
    await shared.dialogClosed(false);
    expect(net.commands.filter(c => c.startsWith('mac:'))).toEqual(['mac:devices']);
  });

  it('a ready tab skips the extra read only when nothing changed', async () => {
    const { shared, net } = await setUp();
    expect(shared.state().status).toBe('ready');
    net.commands.length = 0;
    await shared.dialogClosed(false);
    expect(net.commands.filter(c => c.startsWith('mac:'))).toEqual([]);
    await shared.dialogClosed(true);
    expect(net.commands.filter(c => c.startsWith('mac:'))).toEqual(['mac:devices', 'mac:list']);
  });

  it('sends an ordinary copy on its own once enrolled, sealed to the other device, and does not list it back here', async () => {
    const { net, recordAndWaitForSend, shared, fromPhone } = await setUp();
    expect(shared.state().status).toBe('ready');
    expect(shared.state().send).toBe(true);
    await recordAndWaitForSend('cargo test -p agora-node', { source: 'claude · amber', machine: 'laptop' });
    expect(net.items).toHaveLength(1);
    await shared.refresh();
    expect(shared.state().entries).toEqual([]);
    await fromPhone.refresh();
    const [entry] = fromPhone.state().entries;
    expect(entry?.preview).toBe('cargo test -p agora-node');
    // ADR-0164 Amendment B: the sending device's name travels sealed with the preview.
    expect(entry?.source).toEqual({ device: 'Safari · macOS · mac', machine: 'laptop', agent: 'claude · amber' });
    expect(await fromPhone.take(entry!)).toBe('cargo test -p agora-node');
  });

  it('never sends a secret-looking copy on its own, but sends it when asked', async () => {
    const { net, history, shared } = await setUp();
    history.record('API_KEY=sk-proj-abcdefghijklmnopqrstuvwxyz012345');
    await settle(); await settle();
    expect(net.items).toEqual([]);
    expect(await shared.share('API_KEY=sk-proj-abcdefghijklmnopqrstuvwxyz012345')).toBe('sent');
    expect(net.items).toHaveLength(1);
  });

  it('sends nothing with sending turned off, and remembers that on this device', async () => {
    const { net, history, shared, memory } = await setUp();
    shared.setSend(false);
    expect(memory.get('agora.clipboard.send')).toBe('off');
    history.record('ls -la');
    await settle(); await settle();
    expect(net.items).toEqual([]);
    shared.setSend(true);
    expect(memory.has('agora.clipboard.send')).toBe(false);
  });

  it('does not send back a copy that came from the other devices, nor the same text twice', async () => {
    const { net, history, recordAndWaitForSend } = await setUp();
    history.record('from the phone', { shared: true });
    await recordAndWaitForSend('make build');
    history.record('make build');
    await settle(); await settle();
    expect(net.items).toHaveLength(1);
  });

  it('sends nothing while a device is not checked here, and says so', async () => {
    const { net, history, shared } = await setUp({ pinned: false });
    expect(shared.state().status).toBe('check');
    history.record('git status');
    expect(await shared.share('git status')).toBe('not-ready');
    expect(net.items).toEqual([]);
  });

  it('asks to set up a device with no key, and waits for one not yet let in', async () => {
    expect((await setUp({ haveKey: false })).shared.state().status).toBe('setup');
    expect((await setUp({ enrolled: false })).shared.state().status).toBe('waiting');
  });

  it('lists the other devices\' items newest first, hides one here only, and starts over for a new owner', async () => {
    const { shared, fromPhone, net } = await setUp();
    await fromPhone.refresh();
    expect(await fromPhone.share('first')).toBe('sent');
    expect(await fromPhone.share('second')).toBe('sent');
    net.items[0]!.at = NOW + 1;
    await shared.refresh();
    expect(shared.state().entries.map((e) => e.preview)).toEqual(['second', 'first']);
    shared.hide(shared.state().entries[0]!.id);
    await shared.refresh();
    expect(shared.state().entries.map((e) => e.preview)).toEqual(['first']);
    expect(net.items).toHaveLength(2);
    shared.attach(undefined, undefined);
    expect(shared.state()).toMatchObject({ status: 'off', entries: [] });
  });

  it('takes a removed item off every device where the hub offers it, and names the device it came from', async () => {
    const { shared, fromPhone, net } = await setUp({ removes: true });
    expect(shared.state().removes).toBe(true);
    await fromPhone.refresh();
    expect(await fromPhone.share('one')).toBe('sent');
    expect(await fromPhone.share('two')).toBe('sent');
    await shared.refresh();
    // The name and the last four characters of the device's id (`deviceLabel`), as the device list shows it.
    expect(shared.state().entries.map((e) => e.source?.device)).toEqual(['Chrome · Android · hone', 'Chrome · Android · hone']);
    const gone = shared.state().entries[0]!;
    shared.hide(gone.id);
    expect(shared.state().entries.map((e) => e.id)).not.toContain(gone.id);
    await until(() => net.commands.includes('mac:remove'));
    expect(net.items.map((x) => toHex(x.itemId))).not.toContain(gone.id);
    expect(net.items).toHaveLength(1);
  });

  it('refuses a send against a changed device set and asks the hub again', async () => {
    const { net, shared } = await setUp();
    // The set changes between the tab's check and the put: the hub refuses the put.
    const real = net.transport('mac');
    let calls = 0;
    shared.attach((async (command: Command) => {
      if (command.put && calls++ === 0) net.bump();
      return real(command);
    }) as unknown as Parameters<typeof shared.attach>[0], 'mac');
    await shared.refresh();
    expect(await shared.share('echo hi')).toBe('failed');
    expect(net.items).toEqual([]);
  });
});
