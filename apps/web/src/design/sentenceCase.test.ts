// Every label and section title is sentence case (visual-language.md type roles; ADR-0024 Amendment B, S4): no small uppercase overline
// comes back, as Team chat's folder labels and the quota panel's heads were until 2026-12-17. Comments may name the rule.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

const files = (dir: string): string[] =>
  readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    if (statSync(p).isDirectory()) return n === 'gen' ? [] : files(p);
    return /\.(css|tsx?)$/.test(n) && !/\.test\.tsx?$/.test(n) ? [p] : [];
  });

const code = (src: string) => src.replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '');

describe('sentence case', () => {
  it('no stylesheet or component sets text in uppercase', () => {
    const hits = files('src').flatMap((f) => {
      const src = code(readFileSync(f, 'utf8'));
      return /text-transform:\s*uppercase|(?:className=|class=|@apply)[^;\n]*\buppercase\b|'[^'\n]*\buppercase\b[^'\n]*'/.test(src) ? [f] : [];
    });
    expect(hits).toEqual([]);
  });
});
