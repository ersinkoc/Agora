import { readFileSync } from 'node:fs';
import { describe, expect, it, vi } from 'vitest';
import { warmFontFor } from './fontWarm';
import { readStyles } from './readStyles';

describe('the Latin Extended face is fetched as a language that needs it is chosen', () => {
  it('asks for the face with Turkish letters when Turkish is chosen, and never for English', () => {
    const load = vi.fn(() => Promise.resolve([] as FontFace[]));
    expect(warmFontFor('tr', { load })).toBe(true);
    expect(warmFontFor('tr-TR', { load })).toBe(true);
    expect(load).toHaveBeenCalledWith('1em "Inter Variable"', 'ğşİ');
    load.mockClear();
    expect(warmFontFor('en', { load })).toBe(false);
    expect(warmFontFor('en-US', { load })).toBe(false);
    expect(load).not.toHaveBeenCalled();
  });

  it('never throws when the browser refuses', () => {
    expect(warmFontFor('tr', { load: () => { throw new Error('no'); } })).toBe(true);
    expect(warmFontFor('tr', { load: () => Promise.reject(new Error('no')) })).toBe(true);
    expect(warmFontFor('tr', undefined)).toBe(false);
  });

  it('names the family the @font-face rules declare, and the letters fall in the Latin Extended range', () => {
    const css = readStyles();
    expect(css).toContain("font-family: 'Inter Variable';");
    const ext = /url\('\.\/fonts\/inter-latin-ext\.woff2'\)[^}]*unicode-range:([^;]+);/.exec(css)?.[1] ?? '';
    const ranges = ext.split(',').map((r) => r.trim().replace(/^U\+/i, '').split('-').map((x) => parseInt(x, 16)));
    for (const ch of 'ğşİ') {
      const cp = ch.codePointAt(0) ?? 0;
      expect(ranges.some(([a = 0, b = a]) => cp >= a && cp <= b)).toBe(true);
    }
  });

  it('is started by the language choice itself', () => {
    expect(readFileSync('src/i18n.ts', 'utf8')).toMatch(/export function setLanguage[^{]*{\r?\n  const lang = pickLanguage\(tag\);\r?\n  warmFontFor\(lang\);/);
  });
});
