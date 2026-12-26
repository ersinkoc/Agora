// Wire version defined by schema/preview-inspection/v1.json. Keep the validator usable as a standalone ESM file.
export const BRIDGE = 'preview-inspect';
export const VERSION = 1;
export const BOOTSTRAP_MS = 2_000;
export const SELECTION_MS = 60_000;
export const MAX_ROLE_BYTES = 64;
export const MAX_SELECTOR_BYTES = 2_048;
export const MAX_TEXT_BYTES = 4_096;
export const MAX_PATH_BYTES = 2_048;
export const MAX_COORDINATE = 1_000_000;
const MAX_MESSAGE_BYTES = 16_384;
export const MAX_MESSAGES_PER_SECOND = 10;
const encoder = new TextEncoder();
const fields = ['bridge', 'version', 'type', 'session', 'generation'];
const extra = new Map([
  ['hello', []], ['ready', ['document']], ['connect', ['document']],
  ['armed', ['document']], ['cancel', ['document']],
  ['selected', ['document', 'element']], ['ended', ['document', 'reason']],
]);
const reasons = new Set(['cancelled', 'timeout', 'navigation', 'unsupported', 'invalid', 'rate_limited', 'disposed']);
const elementKeys = ['tag', 'role', 'selector', 'text', 'textTruncated', 'path', 'pathTruncated', 'rect'];
const rectKeys = ['x', 'y', 'width', 'height'];

function plain(value) {
  if (value === null || typeof value !== 'object') return false;
  const proto = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null;
}

function exactKeys(value, keys) {
  return Reflect.ownKeys(value).length === keys.length
    && keys.every((key) => {
      const field = Object.getOwnPropertyDescriptor(value, key);
      return field?.enumerable === true && Object.hasOwn(field, 'value');
    });
}

const nonce = (value) => typeof value === 'string' && value.length === 32 && !/[^0-9a-f]/u.test(value);
export const validTag = (tag) => typeof tag === 'string' && tag.length <= 64 && /^[a-z]/u.test(tag) && !/[^a-z0-9-]/u.test(tag);
const bounded = (value, limit) => typeof value === 'string' && value.length <= limit && encoder.encode(value).length <= limit;
const nullable = (value, limit) => value === null || bounded(value, limit);
const coordinate = (value) => Number.isFinite(value) && Math.abs(value) <= MAX_COORDINATE;

function validElement(value) {
  if (!plain(value) || !exactKeys(value, elementKeys)) return false;
  const { tag, role, selector, text, textTruncated, path, pathTruncated, rect } = value;
  return validTag(tag)
    && nullable(role, MAX_ROLE_BYTES) && nullable(selector, MAX_SELECTOR_BYTES) && nullable(text, MAX_TEXT_BYTES)
    && typeof textTruncated === 'boolean' && typeof pathTruncated === 'boolean'
    && bounded(path, MAX_PATH_BYTES) && path.startsWith('/') && !/[?#]/u.test(path)
    && plain(rect) && exactKeys(rect, rectKeys)
    && coordinate(rect.x) && coordinate(rect.y)
    && coordinate(rect.width) && rect.width >= 0 && coordinate(rect.height) && rect.height >= 0;
}

// Other postMessage users can share the window. Only bridge traffic belongs to this protocol's rate and error handling.
export function isPreviewInspectionWindowMessage(value) {
  if (!plain(value)) return false;
  const marker = Object.getOwnPropertyDescriptor(value, 'bridge');
  return marker?.value === BRIDGE;
}

export function validatePreviewInspectionMessage(value) {
  if (!plain(value)) return false;
  const kind = Object.getOwnPropertyDescriptor(value, 'type');
  const additional = kind && Object.hasOwn(kind, 'value') && extra.get(kind.value);
  if (!additional || !exactKeys(value, [...fields, ...additional])) return false;
  const { bridge, version, type, session, generation, document, element, reason } = value;
  if (bridge !== BRIDGE || version !== VERSION || !nonce(session) || !Number.isSafeInteger(generation) || generation < 0) return false;
  if (type !== 'hello' && !nonce(document)) return false;
  if (type === 'selected' && !validElement(element)) return false;
  if (type === 'ended' && !reasons.has(reason)) return false;
  // At this point every own key, nested object and primitive has a known, bounded representation.
  return encoder.encode(JSON.stringify(value)).length <= MAX_MESSAGE_BYTES;
}

export function inspectionNonce() {
  const bytes = globalThis.crypto.getRandomValues(new Uint8Array(16));
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
}

export function inspectionRateGate() {
  const recent = [];
  return () => {
    const now = performance.now();
    while (recent.length && recent[0] <= now - 1_000) recent.shift();
    if (recent.length >= MAX_MESSAGES_PER_SECOND) return false;
    recent.push(now);
    return true;
  };
}

export function closeInspectionPorts(ports) {
  for (const port of ports) port.close();
}
