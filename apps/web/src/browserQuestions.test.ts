import { expect, it } from 'vitest';

// The macOS desktop app's webview shows no `confirm`, `alert` or `prompt` and answers no at once, so what the person asked for silently
// never happens (t-13191). The window asks in its own dialog (`components/AskDialog.tsx`).
const sources = import.meta.glob<string>(['./**/*.ts', './**/*.tsx', '!./**/*.test.ts', '!./**/*.test.tsx', '!./gen/**'], { query: '?raw', import: 'default', eager: true });
const question = /\b(?:window|globalThis|self|top|parent)\??\.(?:confirm|alert|prompt)\b\s*(?:\?\.)?\(/;

it('no part of the window asks with the browser\'s own question', () => {
  expect(Object.keys(sources).length).toBeGreaterThan(300);
  expect(question.test('if (!window.confirm(t("x"))) return;')).toBe(true);
  expect(Object.entries(sources).filter(([, text]) => question.test(text)).map(([file]) => file)).toEqual([]);
});
