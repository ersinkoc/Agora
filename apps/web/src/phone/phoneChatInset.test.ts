import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';

// jsdom reports zero safe-area insets. The phone's message screen has no bottom navigation to reserve this space.
it('keeps the Team chat composer clear of the home indicator', () => {
  const css = readFileSync('src/phone/phone.css', 'utf8');
  const rule = /\.phone-chat \.chat-mailbox__compose\s*\{([^}]*)\}/.exec(css);
  expect(rule?.[1]).toMatch(/padding-bottom:\s*max\(var\(--space-3\), env\(safe-area-inset-bottom\)\)/);
});

it('preserves the bottom inset in the compact landscape layout', () => {
  const css = readFileSync('src/phone/phone.css', 'utf8');
  const rule = /@media \(max-height: 420px\)\s*\{\s*\.phone-chat \.chat-mailbox__compose\s*\{([^}]*)\}/.exec(css);
  expect(rule?.[1]).toContain('max(var(--space-2), env(safe-area-inset-bottom))');
});
