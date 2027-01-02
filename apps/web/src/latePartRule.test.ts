import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, it } from 'vitest';

// t-19513: a part whose file did not come took the whole window away where it was a plain `lazy` of React with no boundary around it.
// `lazyPart` brings one; a plain `lazy` is allowed in its file alone.
it('every late part of the window goes through lazyPart', () => {
  const plain: string[] = [];
  for (const file of readdirSync(import.meta.dirname, { recursive: true, encoding: 'utf8' })) {
    const name = file.replaceAll('\\', '/');
    if (!/\.tsx?$/.test(name) || /\.test\./.test(name) || name.startsWith('gen/')) continue;
    const source = readFileSync(join(import.meta.dirname, file), 'utf8');
    if (/\{[^}]*\blazy\b[^}]*\}\s*from\s*['"]react['"]/.test(source) || /\bReact\.lazy\(/.test(source)) plain.push(name);
  }
  expect(plain).toEqual(['components/UpdatedNotice.tsx']);
}, 30_000);
