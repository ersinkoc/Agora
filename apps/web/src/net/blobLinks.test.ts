// @vitest-environment node
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { expect, it } from 'vitest';

// t-13191: in the desktop app on Linux a link to a blob of the window's own that has no `download` would take the window to the blob.
// It looks file by file: a file with one named and one unnamed blob link passes.
it('gives every blob address the window makes to a link with a download name', () => {
  const src = fileURLToPath(new URL('..', import.meta.url));
  const files = (readdirSync(src, { recursive: true }) as string[]).filter((f) => /\.tsx?$/.test(f) && !/\.test\.tsx?$/.test(f));
  const makes = files.filter((f) => /\bcreateObjectURL\b/.test(readFileSync(join(src, f), 'utf8')));
  expect(makes.length).toBeGreaterThan(5);
  expect(makes.filter((f) => !/\.download = /.test(readFileSync(join(src, f), 'utf8')))).toEqual([]);
});
