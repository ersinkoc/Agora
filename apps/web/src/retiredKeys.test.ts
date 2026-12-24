// t-4393 (follow-ups sweep 8): words whose component is gone leave the locales with it, so a translator is never asked for a sentence no
// screen shows. LiveSummary.tsx went with t-4239 (the agent pane's head card); its two keys stayed behind. A key listed here must be in
// no locale and named by no source file.
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

const RETIRED = ['live-summary', 'live-open-changes'];
const LOCALES = join(__dirname, '../../../locales');
const walk = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(join(dir, e.name)) : [join(dir, e.name)]));

describe('retired words', () => {
  it('are in no locale file', () => {
    for (const lang of readdirSync(LOCALES)) {
      for (const file of readdirSync(join(LOCALES, lang)).filter((f) => f.endsWith('.ftl'))) {
        const text = readFileSync(join(LOCALES, lang, file), 'utf8');
        for (const key of RETIRED) expect(new RegExp(`^${key} =`, 'm').test(text), `${lang}/${file}: ${key}`).toBe(false);
      }
    }
  });

  it('are named by no source file', () => {
    for (const path of walk(__dirname).filter((p) => /\.(tsx?|css)$/.test(p) && !p.endsWith('retiredKeys.test.ts'))) {
      const text = readFileSync(path, 'utf8');
      for (const key of RETIRED) expect(text.includes(`'${key}'`), `${path}: ${key}`).toBe(false);
    }
  }, 30_000); // Reading source files takes 0.04–0.2 s on WHITE normally, but can exceed 5 s under disk load.
});
