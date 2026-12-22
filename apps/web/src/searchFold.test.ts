import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, it } from 'vitest';
import { searchFold } from './searchFold';

it('compares text the same way on every computer, a Turkish one too (F518950)', () => {
  for (const [text, typed] of [['INSTALL.md', 'install'], ['İstanbul', 'istanbul'], ['Işık', 'isik'], ['ışık', 'IŞIK'], ['Çalışma', 'calisma'], ['Café', 'CAFE'], ['plain', 'PLAIN']] as const) {
    expect(searchFold(text)).toContain(searchFold(typed));
  }
  expect(searchFold('INSTALL'.toLocaleLowerCase('tr'))).toBe('install');
});

// `toLocaleLowerCase()` follows the computer's language, so a test on an English one never sees it go wrong.
it('nothing in the window lowers case by the computer\'s language', () => {
  const files = readdirSync(import.meta.dirname, { recursive: true, encoding: 'utf8' }).filter((f) => /\.tsx?$/.test(f) && !/\.test\./.test(f) && !f.startsWith('gen'));
  expect(files.length).toBeGreaterThan(300);
  expect(files.filter((f) => /toLocaleLowerCase\(\s*(?:\)|getLanguage|language)/.test(readFileSync(join(import.meta.dirname, f), 'utf8')))).toEqual([]);
});
