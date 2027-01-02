// @vitest-environment jsdom
// The tests of entryCheck.js once more, on its text as the build writes it.
import { readFileSync } from 'node:fs';
import { expect, it, vi } from 'vitest';
import { pageScriptText } from '../pageScript';

vi.mock('./entryCheck.js?raw', () => ({ default: pageScriptText('entryCheck.js', readFileSync('src/entryCheck.js', 'utf8')) }));
await import('./entryCheck.test');

it('is what the other tests here read', async () => {
  const { default: text } = await import('./entryCheck.js?raw');
  expect(text).toMatch(/^\(function\(\)\{\S/);
});
