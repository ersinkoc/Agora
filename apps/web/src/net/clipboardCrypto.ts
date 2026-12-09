// ADR-0164. Clipboard text and labels are decrypted only by an enrolled device.
// The caller supplies the authorized recipients and persists the private CryptoKey locally.
const RSA_BITS = 3072;
const RSA_BYTES = RSA_BITS / 8;
const IV_BYTES = 12;
const TAG_BITS = 128;
const TAG_BYTES = TAG_BITS / 8;
const BODY_BYTES = 64 * 1024;
const PREVIEW_BYTES = 4 * 1024;
const EXCERPT_POINTS = 160;
const LABEL_BYTES = 256;
const LABELS = ['device', 'machine', 'agent'] as const;
const AES = { name: 'AES-GCM', length: 256 } as const;
const RSA = { name: 'RSA-OAEP', hash: 'SHA-256' } as const;
const EXPONENT = new Uint8Array([1, 0, 1]);
const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });

export interface ClipboardDeviceKey {
  readonly privateKey: CryptoKey;
  readonly publicKeySpki: Uint8Array;
}

export interface ClipboardRecipient {
  readonly deviceId: string;
  readonly publicKeySpki: Uint8Array;
}

export interface ClipboardReader {
  readonly deviceId: string;
  readonly privateKey: CryptoKey;
}

export interface ClipboardSealedPart {
  readonly iv: Uint8Array;
  readonly ciphertext: Uint8Array;
}

export interface ClipboardKeyWrap {
  readonly deviceId: string;
  readonly wrappedKey: Uint8Array;
}

export interface ClipboardEnvelope {
  readonly preview: ClipboardSealedPart;
  readonly body: ClipboardSealedPart;
  readonly wraps: readonly ClipboardKeyWrap[];
}

export type ClipboardSource = { readonly [K in typeof LABELS[number]]?: string };
export interface ClipboardText {
  readonly text: string;
  readonly source?: ClipboardSource;
}

type Part = 'preview' | 'body';

export async function generateClipboardDeviceKey(): Promise<ClipboardDeviceKey> {
  const keys = await crypto.subtle.generateKey({ ...RSA, modulusLength: RSA_BITS, publicExponent: EXPONENT }, false, ['wrapKey', 'unwrapKey']);
  return {
    privateKey: keys.privateKey,
    publicKeySpki: new Uint8Array(await crypto.subtle.exportKey('spki', keys.publicKey)),
  };
}

function isClipboardRsa(key: CryptoKey): boolean {
  if (key.algorithm.name !== RSA.name) return false;
  const { modulusLength, publicExponent, hash } = key.algorithm as RsaHashedKeyAlgorithm;
  return modulusLength === RSA_BITS && hash.name === RSA.hash &&
    publicExponent.length === EXPONENT.length && publicExponent.every((byte, i) => byte === EXPONENT[i]);
}

// These JSON arrays are encoded verbatim as UTF-8. The part domain authenticates the
// item and preview/body role. The key domain binds a wrap to its item and recipient.
function aesParams(itemId: string, part: Part, iv: Uint8Array<ArrayBuffer>): AesGcmParams {
  return {
    name: AES.name, iv, tagLength: TAG_BITS,
    additionalData: encoder.encode(JSON.stringify(['clipboard-v1', 'part', itemId, part])),
  };
}

function oaepParams(itemId: string, deviceId: string): RsaOaepParams {
  return { name: RSA.name, label: encoder.encode(JSON.stringify(['clipboard-v1', 'key', itemId, deviceId])) };
}

function excerpt(text: string): string {
  let index = 0;
  let points = 0;
  for (const point of text) {
    if (points++ === EXCERPT_POINTS) break;
    index += point.length;
  }
  return text.slice(0, index);
}

function sourceLabel(text: string): string {
  let bytes = 0;
  let index = 0;
  for (const point of text) {
    bytes += encoder.encode(point).length;
    if (bytes > LABEL_BYTES) break;
    index += point.length;
  }
  return text.slice(0, index);
}

function previewOf(item: ClipboardText): ClipboardText {
  const source: { device?: string; machine?: string; agent?: string } = {};
  for (const label of LABELS) {
    const value = item.source?.[label];
    if (value !== undefined) source[label] = sourceLabel(value);
  }
  return Object.keys(source).length > 0 ? { text: excerpt(item.text), source } : { text: excerpt(item.text) };
}

async function sealPart(
  itemId: string, part: Part, iv: Uint8Array<ArrayBuffer>, key: CryptoKey, bytes: Uint8Array<ArrayBuffer>,
): Promise<ClipboardSealedPart> {
  return { iv, ciphertext: new Uint8Array(await crypto.subtle.encrypt(aesParams(itemId, part, iv), key, bytes)) };
}

export async function sealClipboardItem(
  itemId: string, item: ClipboardText, recipients: readonly ClipboardRecipient[],
): Promise<ClipboardEnvelope> {
  if (!itemId || recipients.length === 0 || recipients.some(({ deviceId }) => !deviceId) ||
      new Set(recipients.map(({ deviceId }) => deviceId)).size !== recipients.length) {
    throw new TypeError('clipboard.invalid_recipients');
  }
  // UTF-8 never takes fewer bytes than the number of UTF-16 code units.
  if (item.text.length > BODY_BYTES) throw new RangeError('clipboard.body_too_large');
  const bodyBytes = encoder.encode(item.text);
  if (bodyBytes.length > BODY_BYTES) throw new RangeError('clipboard.body_too_large');
  if (decoder.decode(bodyBytes) !== item.text) throw new TypeError('clipboard.invalid_text');
  const previewBytes = encoder.encode(JSON.stringify(previewOf(item)));
  if (previewBytes.length > PREVIEW_BYTES) throw new RangeError('clipboard.preview_too_large');

  const previewIv = crypto.getRandomValues(new Uint8Array(IV_BYTES));
  const bodyIv = crypto.getRandomValues(new Uint8Array(IV_BYTES));
  if (previewIv.every((byte, i) => byte === bodyIv[i])) throw new Error('clipboard.iv_collision');

  // Native wrapKey exports the ephemeral content key inside Web Crypto.
  const key = await crypto.subtle.generateKey(AES, true, ['encrypt']);
  const [preview, body, wraps] = await Promise.all([
    sealPart(itemId, 'preview', previewIv, key, previewBytes),
    sealPart(itemId, 'body', bodyIv, key, bodyBytes),
    Promise.all(recipients.map(async ({ deviceId, publicKeySpki }) => {
      const wrappingKey = await crypto.subtle.importKey('spki', new Uint8Array(publicKeySpki), RSA, false, ['wrapKey']);
      if (!isClipboardRsa(wrappingKey)) throw new TypeError('clipboard.invalid_key');
      const wrappedKey = new Uint8Array(await crypto.subtle.wrapKey('raw', key, wrappingKey, oaepParams(itemId, deviceId)));
      return { deviceId, wrappedKey };
    })),
  ]);
  return { preview, body, wraps };
}

async function openPart(
  itemId: string, reader: ClipboardReader, part: Part, sealed: ClipboardSealedPart, wrappedKey: Uint8Array,
): Promise<string> {
  const limit = part === 'preview' ? PREVIEW_BYTES : BODY_BYTES;
  if (!itemId || !reader.deviceId || wrappedKey.length !== RSA_BYTES || sealed.iv.length !== IV_BYTES ||
      sealed.ciphertext.length < TAG_BYTES || sealed.ciphertext.length > limit + TAG_BYTES) {
    throw new TypeError('clipboard.invalid_envelope');
  }
  const { privateKey } = reader;
  if (privateKey.type !== 'private' || privateKey.extractable || !isClipboardRsa(privateKey) || !privateKey.usages.includes('unwrapKey')) {
    throw new TypeError('clipboard.invalid_key');
  }
  const params = aesParams(itemId, part, new Uint8Array(sealed.iv));
  const ciphertext = new Uint8Array(sealed.ciphertext);
  const key = await crypto.subtle.unwrapKey('raw', new Uint8Array(wrappedKey), privateKey, oaepParams(itemId, reader.deviceId), AES, false, ['decrypt']);
  // AES raw import infers the length from the bytes, so explicitly require AES-256 after unwrapping.
  if ((key.algorithm as AesKeyAlgorithm).length !== AES.length) throw new TypeError('clipboard.invalid_key');
  const opened = await crypto.subtle.decrypt(params, key, ciphertext);
  if (opened.byteLength > limit) throw new RangeError('clipboard.part_too_large');
  return decoder.decode(opened);
}

export async function openClipboardPreview(
  itemId: string, reader: ClipboardReader, preview: ClipboardSealedPart, wrappedKey: Uint8Array,
): Promise<ClipboardText> {
  const parsed: unknown = JSON.parse(await openPart(itemId, reader, 'preview', preview, wrappedKey));
  if (!parsed || typeof parsed !== 'object' || !('text' in parsed) ||
      typeof parsed.text !== 'string' || excerpt(parsed.text) !== parsed.text) {
    throw new TypeError('clipboard.invalid_preview');
  }
  if (!('source' in parsed)) return { text: parsed.text };
  if (!parsed.source || typeof parsed.source !== 'object' || Array.isArray(parsed.source)) {
    throw new TypeError('clipboard.invalid_preview');
  }
  const labels = parsed.source as Record<string, unknown>;
  const source: { device?: string; machine?: string; agent?: string } = {};
  for (const label of LABELS) {
    const value = labels[label];
    if (value === undefined) continue;
    if (typeof value !== 'string' || encoder.encode(value).length > LABEL_BYTES) throw new TypeError('clipboard.invalid_preview');
    source[label] = value;
  }
  return { text: parsed.text, source };
}

export function openClipboardBody(
  itemId: string, reader: ClipboardReader, body: ClipboardSealedPart, wrappedKey: Uint8Array,
): Promise<string> {
  return openPart(itemId, reader, 'body', body, wrappedKey);
}
