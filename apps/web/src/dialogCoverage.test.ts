import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, it } from 'vitest';

// Dialogs that supply their own return path or an unconditional Radix trigger can use Radix directly.
// A menu, a conditional trigger and a standalone dialog all need the kit's default.
it('every window dialog has a way back for the keyboard', () => {
  const missing: string[] = [];
  let checked = 0;
  for (const file of readdirSync(import.meta.dirname, { recursive: true, encoding: 'utf8' })) {
    if (!/\.tsx?$/.test(file) || /\.test\./.test(file) || file.startsWith('gen') || file.replaceAll('\\', '/') === 'components/kit/Dialog.tsx') continue;
    const source = readFileSync(join(import.meta.dirname, file), 'utf8');
    if (!/from ['"]@radix-ui\/react-dialog['"]/.test(source)) continue;
    const contents = [...source.matchAll(/<Dialog\.Content\b[\s\S]*?<\/Dialog\.Content>/g)];
    if (!contents.length || !source.includes('import * as Dialog from')) missing.push(file);
    for (const content of contents) {
      checked++;
      // Text cannot follow component boundaries. A Content whose Root lives elsewhere counts as missing.
      const start = source.lastIndexOf('<Dialog.Root', content.index);
      const root = source.slice(start, content.index);
      const missingRoot = start < 0 || root.includes('</Dialog.Root>');
      if (missingRoot || (!content[0].includes('onCloseAutoFocus=') && !/^\s*<Dialog\.Trigger\b/m.test(root))) {
        missing.push(`${file}:${source.slice(0, content.index).split('\n').length}`);
      }
    }
  }
  expect(checked).toBeGreaterThan(0);
  expect(missing).toEqual([]);
}, 30_000); // Reading source files takes 0.04–0.2 s on WHITE normally, but can exceed 5 s under disk load.
