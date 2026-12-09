import { beforeAll, describe, expect, it } from 'vitest';
import {
  generateClipboardDeviceKey, openClipboardBody, openClipboardPreview, sealClipboardItem,
  type ClipboardDeviceKey, type ClipboardEnvelope, type ClipboardReader,
} from './clipboardCrypto';

const itemId = 'clip-23';
const text = '\uFEFFClipboard fixture 🧪\n'.repeat(12);
const source = { device: 'Fixture device', machine: 'Fixture machine', agent: 'Fixture agent' };
const encoder = new TextEncoder();
const utf8Json = (value: readonly string[]) => encoder.encode(JSON.stringify(value));

let deviceA: ClipboardDeviceKey;
let deviceB: ClipboardDeviceKey;
let readerA: ClipboardReader;
let readerB: ClipboardReader;
let envelope: ClipboardEnvelope;
let wrapA: Uint8Array;
let wrapB: Uint8Array;

beforeAll(async () => {
  [deviceA, deviceB] = await Promise.all([generateClipboardDeviceKey(), generateClipboardDeviceKey()]);
  readerA = { deviceId: 'web-a', privateKey: deviceA.privateKey };
  readerB = { deviceId: 'web-b', privateKey: deviceB.privateKey };
  envelope = await sealClipboardItem(itemId, { text, source }, [
    { deviceId: readerA.deviceId, publicKeySpki: deviceA.publicKeySpki },
    { deviceId: readerB.deviceId, publicKeySpki: deviceB.publicKeySpki },
  ]);
  wrapA = envelope.wraps.find(({ deviceId }) => deviceId === readerA.deviceId)!.wrappedKey;
  wrapB = envelope.wraps.find(({ deviceId }) => deviceId === readerB.deviceId)!.wrappedKey;
}, 15000);

describe('the clipboard envelope (ADR-0164)', () => {
  it('lets both authorized devices open either part and keeps the full source with the preview', async () => {
    const expected = { text: [...text].slice(0, 160).join(''), source };
    for (const [reader, wrap] of [[readerA, wrapA], [readerB, wrapB]] as const) {
      await expect(openClipboardPreview(itemId, reader, envelope.preview, wrap)).resolves.toEqual(expected);
      await expect(openClipboardBody(itemId, reader, envelope.body, wrap)).resolves.toBe(text);
      expect(wrap).toHaveLength(384);
    }
    expect(envelope.preview.iv).toHaveLength(12);
    expect(envelope.body.iv).toHaveLength(12);
    expect(envelope.body.iv).not.toEqual(envelope.preview.iv);
    expect(envelope.body.ciphertext).toHaveLength(encoder.encode(text).length + 16);
  });

  it('creates a separate non-extractable RSA-OAEP private key and publishes SPKI DER', async () => {
    expect(deviceA.privateKey).toMatchObject({
      type: 'private', extractable: false, usages: ['unwrapKey'],
      algorithm: { name: 'RSA-OAEP', modulusLength: 3072, hash: { name: 'SHA-256' } },
    });
    await expect(crypto.subtle.exportKey('pkcs8', deviceA.privateKey)).rejects.toThrow();
    const publicKey = await crypto.subtle.importKey('spki', new Uint8Array(deviceA.publicKeySpki),
      { name: 'RSA-OAEP', hash: 'SHA-256' }, true, ['wrapKey']);
    expect(publicKey.type).toBe('public');
    expect(await crypto.subtle.exportKey('spki', publicKey)).toEqual(new Uint8Array(deviceA.publicKeySpki).buffer);
  });

  it('authenticates the recipient ID even when the caller uses the correct private key', async () => {
    await expect(openClipboardBody(itemId, readerB, envelope.body, wrapA)).rejects.toThrow();
    await expect(openClipboardBody(itemId, { ...readerA, deviceId: readerB.deviceId }, envelope.body, wrapA)).rejects.toThrow();
    await expect(openClipboardBody(itemId + '-changed', readerA, envelope.body, wrapA)).rejects.toThrow();
  });

  it('interoperates with the exact native encodings and also authenticates the part ID independently of the wrap', async () => {
    const rsa = { name: 'RSA-OAEP', hash: 'SHA-256' } as const;
    const aes = { name: 'AES-GCM', length: 256 } as const;
    const oaep = (id: string) => ({ name: rsa.name, label: utf8Json(['clipboard-v1', 'key', id, readerA.deviceId]) });
    // The test alone imports the content key as extractable to give the same ciphertext a valid OAEP wrap for a different ID.
    const key = await crypto.subtle.unwrapKey('raw', new Uint8Array(wrapA), deviceA.privateKey, oaep(itemId), aes, true, ['decrypt']);
    const plaintext = await crypto.subtle.decrypt({
      name: aes.name, iv: new Uint8Array(envelope.body.iv), tagLength: 128,
      additionalData: utf8Json(['clipboard-v1', 'part', itemId, 'body']),
    }, key, new Uint8Array(envelope.body.ciphertext));
    expect(new TextDecoder('utf-8', { ignoreBOM: true }).decode(plaintext)).toBe(text);

    const otherId = itemId + '-other';
    const publicKey = await crypto.subtle.importKey('spki', new Uint8Array(deviceA.publicKeySpki), rsa, false, ['wrapKey']);
    const relabelledWrap = new Uint8Array(await crypto.subtle.wrapKey('raw', key, publicKey, oaep(otherId)));
    await expect(openClipboardBody(otherId, readerA, envelope.body, relabelledWrap)).rejects.toThrow();
    await expect(openClipboardBody(itemId, readerA, envelope.preview, wrapA)).rejects.toThrow();
    await expect(openClipboardPreview(itemId, readerA, envelope.body, wrapA)).rejects.toThrow();
  });

  it('rejects altered ciphertext, IVs and wrapped keys', async () => {
    const flipped = (bytes: Uint8Array) => {
      const altered = new Uint8Array(bytes);
      altered[0] = (altered[0] ?? 0) ^ 1;
      return altered;
    };
    for (const altered of [
      { ...envelope.body, ciphertext: flipped(envelope.body.ciphertext) },
      { ...envelope.body, iv: flipped(envelope.body.iv) },
    ]) {
      await expect(openClipboardBody(itemId, readerA, altered, wrapA)).rejects.toThrow();
    }
    await expect(openClipboardPreview(itemId, readerA, envelope.preview, flipped(wrapA))).rejects.toThrow();
  });

  it('checks envelope lengths before decrypting and refuses ambiguous recipients', async () => {
    const recipient = { deviceId: readerA.deviceId, publicKeySpki: deviceA.publicKeySpki };
    await expect(sealClipboardItem(itemId, { text }, [])).rejects.toThrow('clipboard.invalid_recipients');
    await expect(sealClipboardItem(itemId, { text }, [recipient, recipient])).rejects.toThrow('clipboard.invalid_recipients');
    await expect(openClipboardBody(itemId, readerA, { ...envelope.body, iv: new Uint8Array(11) }, wrapA)).rejects.toThrow('clipboard.invalid_envelope');
    await expect(openClipboardBody(itemId, readerA, envelope.body, wrapA.subarray(1))).rejects.toThrow('clipboard.invalid_envelope');
    await expect(openClipboardBody(itemId, readerA, {
      ...envelope.body, ciphertext: new Uint8Array(65536 + 17),
    }, wrapA)).rejects.toThrow('clipboard.invalid_envelope');
    await expect(openClipboardPreview(itemId, readerA, {
      ...envelope.preview, ciphertext: new Uint8Array(4096 + 17),
    }, wrapA)).rejects.toThrow('clipboard.invalid_envelope');
  });

  it('checks the 64 KiB limit as UTF-8 bytes and clips source labels at a code point boundary', async () => {
    const recipient = { deviceId: readerA.deviceId, publicKeySpki: deviceA.publicKeySpki };
    const exact = '🧪'.repeat(16_384);
    const id = itemId + '-at-cap';
    const sealed = await sealClipboardItem(id, { text: exact, source: { agent: 'a' + '🧪'.repeat(65) } }, [recipient]);
    const wrapped = sealed.wraps[0]!.wrappedKey;
    await expect(openClipboardBody(id, readerA, sealed.body, wrapped)).resolves.toBe(exact);
    await expect(openClipboardPreview(id, readerA, sealed.preview, wrapped)).resolves.toEqual({
      text: '🧪'.repeat(160), source: { agent: 'a' + '🧪'.repeat(63) },
    });
    await expect(sealClipboardItem(id, { text: exact + 'a' }, [recipient])).rejects.toThrow('clipboard.body_too_large');
  });
});
