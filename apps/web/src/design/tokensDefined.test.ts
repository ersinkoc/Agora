// Every size token a stylesheet or component reads is one tokens.css (or another stylesheet) defines. A misspelt one (`--space-5`,
// `--text-18`, `--radius-2`) is not an error anywhere: the declaration is dropped and the element quietly takes its inherited size or
// none, as Team chat's subject (13 px instead of 18) and the Office tour caption (square corners) did until 2026-12-18.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

const files = (dir: string, re: RegExp): string[] =>
  readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    if (statSync(p).isDirectory()) return n === 'gen' ? [] : files(p, re);
    return re.test(n) && !/\.test\.tsx?$/.test(n) ? [p] : [];
  });

const code = (src: string) => src.replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '');

describe('size tokens', () => {
  it('every --text-*, --space-* and --radius-* that is read is defined', () => {
    const defined = new Set(files('src', /\.css$/).flatMap((f) => [...code(readFileSync(f, 'utf8')).matchAll(/(--[\w-]+)\s*:/g)].map((m) => m[1] ?? '')));
    const missing = files('src', /\.(css|tsx?)$/).flatMap((f) =>
      [...code(readFileSync(f, 'utf8')).matchAll(/var\((--(?:text|space|radius)-[\w-]+)/g)]
        .map((m) => m[1] ?? '')
        // Tailwind's own theme variables (`--text-sm--line-height`) come from Tailwind, not from these stylesheets.
        .filter((name) => !/^--\w+-\w+--/.test(name) && !defined.has(name))
        .map((name) => `${f}: ${name}`));
    expect(missing).toEqual([]);
  });
});
