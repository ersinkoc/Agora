import { existsSync, readFileSync, statSync } from 'node:fs';
import { dirname, join } from 'node:path/posix';
import { expect, it } from 'vitest';

// What the sign-in screen downloads is what `main.tsx` reaches by plain imports. The window's own rules (layouts, commands, key files, theme
// packs) came along once through a single call for kept packs, and nothing looked different. So the list is held here.
const found = (from: string, to: string): string | undefined =>
  [to, `${to}.ts`, `${to}.tsx`, `${to}/index.ts`, `${to}/index.tsx`].map((p) => join(dirname(from), p)).find((p) => existsSync(p) && statSync(p).isFile());

it('the sign-in brings nothing of layouts, commands, key files or theme packs', () => {
  const seen = new Set(['src/main.tsx']);
  for (const path of seen) {
    const source = readFileSync(path, 'utf8');
    for (const m of source.matchAll(/^(?:import|export)\s(?!type\b)([^'";]*?)(?:\sfrom\s*)?['"](\.[^'"]+)['"]/gm)) {
      // `import { type A, type B } from` brings nothing either.
      const names = (m[1] as string).trim();
      if (/^\{.*\}$/s.test(names) && names.slice(1, -1).split(',').every((n) => !n.trim() || n.trim().startsWith('type '))) continue;
      const to = found(path, m[2] as string);
      if (to && /\.tsx?$/.test(to)) seen.add(to);
    }
  }
  expect(seen).toContain('src/themes/store.ts');
  expect([...seen].filter((p) => /^src\/(?:layout\/|keys\/(?:commands|file)\.ts|themes\/(?:kept|pack)\.ts)/.test(p))).toEqual([]);
  // The window hears another tab's kept packs instead, from the moment its chunk runs.
  expect(readFileSync('src/windowMain.tsx', 'utf8')).toMatch(/^initKeptPacks\(\);$/m);
});
