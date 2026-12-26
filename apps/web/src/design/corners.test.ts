import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { compile } from 'tailwindcss';
import { expect, it } from 'vitest';
import { readStyles } from './readStyles';

// Tailwind can emit both a token and a side utility for one name. Check what it builds, not just the class names.
it('keeps the small and large radii on every corner, including in @apply', async () => {
  const defaults = readFileSync(createRequire(import.meta.url).resolve('tailwindcss/theme.css'), 'utf8');
  const theme = readStyles().match(/@theme inline\s*\{[^}]*\}/)?.[0];
  expect(theme).toBeDefined();
  const sheet = await compile([defaults, theme, '@tailwind utilities; .action { @apply rounded-s; }'].join('\n'));
  const css = sheet.build(['rounded-s', 'rounded-l', 'rounded-ee-xs']);
  expect(css).toContain('border-radius: var(--radius-s)');
  expect(css).toContain('border-radius: var(--radius-l)');
  expect(css).not.toMatch(/border-(?:start-start|end-start|top-left|bottom-left)-radius:/);
  expect(css).toContain('border-end-end-radius: var(--radius-xs)');
});
