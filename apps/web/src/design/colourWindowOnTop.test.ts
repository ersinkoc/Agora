import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, it } from 'vitest';

// The colour window is asked from pages, menus and other windows alike (ColourChoice.tsx), so it lies over every one of them. At 60 it opened
// under Group titles at 70, where nobody could see it (t-17164).
const layers = (text: string) => [...text.matchAll(/\bz-\[?(\d+)\]?|z-index:\s*(\d+)/g)].map((m) => Number(m[1] ?? m[2]));

it('opens the colour window over every other window', () => {
  const src = join(import.meta.dirname, '..');
  const files = readdirSync(src, { recursive: true, encoding: 'utf8' }).filter((f) => /\.(tsx|css)$/.test(f) && !f.includes('.test.'));
  const colour = files.filter((f) => f.endsWith('ColourDialog.tsx'));
  expect(colour).toHaveLength(1);
  // Both its window and what dims the page behind it.
  const own = layers(readFileSync(join(src, colour[0]!), 'utf8'));
  expect(own).toHaveLength(2);
  // The small dialog that says a dialog did not come stands in that one's place, the colour window's too, never with it (t-19513).
  const standIn = 'DialogPart.tsx';
  const over = files.filter((f) => !colour.includes(f) && !f.endsWith(standIn)).flatMap((f) => layers(readFileSync(join(src, f), 'utf8')).filter((z) => z >= Math.min(...own)).map((z) => `${f}: ${z}`));
  expect(over).toEqual([]);
});
