import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { BRIDGE, VERSION, BOOTSTRAP_MS, SELECTION_MS, MAX_COORDINATE, MAX_PATH_BYTES,
  MAX_ROLE_BYTES, MAX_SELECTOR_BYTES, MAX_TEXT_BYTES, validatePreviewInspectionMessage as accept } from './protocol.mjs';

const load = (path) => JSON.parse(readFileSync(new URL(`../../schema/preview-inspection/${path}`, import.meta.url), 'utf8'));
const valid = load('fixtures/valid.json');
const invalid = load('fixtures/invalid.json');
const selected = valid.find(({ type }) => type === 'selected');
const override = (patch) => ({ ...selected, element: { ...selected.element, ...patch } });

test('the version-1 JSON contract and golden messages', () => {
  const schema = load('v1.json');
  assert.equal(schema.properties.bridge.const, BRIDGE);
  assert.equal(schema.properties.version.const, VERSION);
  assert.equal(schema['x-transport'].bootstrapMs, BOOTSTRAP_MS);
  assert.equal(schema['x-transport'].selectionMs, SELECTION_MS);
  assert.equal(schema.$defs.coordinate.maximum, MAX_COORDINATE);
  const props = schema.$defs.element.properties;
  for (const [key, limit] of Object.entries({ role: MAX_ROLE_BYTES, selector: MAX_SELECTOR_BYTES, text: MAX_TEXT_BYTES, path: MAX_PATH_BYTES })) {
    assert.equal(props[key]['x-maxUtf8Bytes'], limit, key);
  }
  for (const message of valid) assert(accept(message), message.type);
  for (const [name, message] of Object.entries(invalid)) assert(!accept(message), name);
});

test('each field and the whole canonical representation have independent byte limits', () => {
  for (const [key, limit] of Object.entries({ role: MAX_ROLE_BYTES, selector: MAX_SELECTOR_BYTES, text: MAX_TEXT_BYTES, path: MAX_PATH_BYTES })) {
    const prefix = key === 'path' ? '/' : '';
    const within = prefix + 'é'.repeat(Math.floor((limit - prefix.length) / 2)) + (prefix ? 'a' : '');
    assert(accept(override({ [key]: within })), key);
    assert(!accept(override({ [key]: within + 'a' })), key);
  }
  assert(accept(override({ tag: 'a'.repeat(64) })));
  assert(!accept(override({ tag: 'a'.repeat(65) })));
  assert(!accept(override({ tag: 'div\n' })));
  assert(!accept(override({ text: '\0'.repeat(4096) })));
});

test('runtime-only malformed values are rejected before serialization', () => {
  const recursive = {};
  recursive.self = recursive;
  const accessor = { ...selected, get element() { throw new Error('must not read accessor'); } };
  const rect = selected.element.rect;
  for (const value of [
    new Uint8Array(4), new Blob(['fixture']), accessor, { ...selected, element: recursive },
    { ...selected, [Symbol('extra')]: 'field' }, override({ text: recursive }),
    override({ rect: { ...rect, x: Infinity } }), override({ rect: { ...rect, width: NaN } }),
  ]) assert(!accept(value));
});
