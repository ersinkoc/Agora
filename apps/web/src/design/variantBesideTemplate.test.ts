// Tailwind builds a class only from what it finds whole in the source. A variant class written straight before a `${…}` in a template
// (`@[16rem]:inline${stale ? ' italic' : ''}`) reaches the scanner as one longer word, so its rule is never built and the element keeps its
// base style (t-11669 step 4: the Agents list's figure stayed hidden in a real browser while every jsdom test passed). A space before the
// `${` keeps the class whole. Variants are the risky ones: a plain utility is usually written whole somewhere else too.
import { readdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { describe, expect, it } from 'vitest';

const src = join(__dirname, '..');
function files(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = join(dir, e.name);
    if (e.isDirectory()) return e.name === 'gen' || e.name === 'node_modules' ? [] : files(p);
    return /\.tsx?$/.test(e.name) && !/\.test\.tsx?$/.test(e.name) ? [p] : [];
  });
}

describe('a variant class beside a template value', () => {
  it('is never written straight before `${`, so Tailwind builds it', () => {
    const found: string[] = [];
    for (const f of files(src)) {
      const text = readFileSync(f, 'utf8');
      for (const m of text.matchAll(/[\w\]\)-]:[a-z][\w.\[\]%/-]*\$\{/g)) found.push(`${relative(src, f)}: ${m[0]}`);
    }
    expect(found).toEqual([]);
  });
});
