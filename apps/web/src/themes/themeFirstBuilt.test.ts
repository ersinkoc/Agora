// The tests of themeFirst.js once more, on its text as the build writes it.
import { readFileSync } from 'node:fs';
import { expect, it, vi } from 'vitest';
import { pageScriptText } from '../../pageScript';

vi.mock('node:fs', async (original) => {
  const fs = await original<typeof import('node:fs')>();
  const read = (file: unknown, ...rest: unknown[]) => {
    const text = (fs.readFileSync as (...all: unknown[]) => unknown)(file, ...rest);
    return String(file).endsWith('/themeFirst.js') ? pageScriptText('themeFirst.js', text as string) : text;
  };
  return { ...fs, readFileSync: read, default: { ...fs, readFileSync: read } };
});
await import('./themeFirst.test');

it('is what the other tests here read', () => {
  expect(readFileSync(new URL('./themeFirst.js', import.meta.url), 'utf8')).toMatch(/^\(function\(\)\{\S/);
});
