import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { clipboardSignedBytes } from './clipboardTransport';
import { toHex } from './approval';

it('matches the Rust clipboard signing vector for the published wire fixture', () => {
  const request = agora.v1.CommandRequest.decode(readFileSync(new URL(
    '../../../../schema/fixtures/clipboard/agora.v1.CommandRequest.clip-put.bin', import.meta.url,
  )));
  const vector = JSON.parse(readFileSync(new URL(
    '../../../../schema/fixtures/signing/clipboard-v1.json', import.meta.url,
  ), 'utf8'));
  expect(toHex(clipboardSignedBytes(request.clipboard!))).toBe(vector.signed_hex);
});
