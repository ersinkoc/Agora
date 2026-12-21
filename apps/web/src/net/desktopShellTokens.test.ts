import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { expect, it } from 'vitest';

// The connect screen copies the window's design tokens by value (apps/desktop/ui/shell.css). This keeps the copy honest: every
// token the shell defines must equal tokens.css's value in the same scheme, so a palette change cannot silently fork the desktop
// screen's look (agent-272's read of t-11056). The shell's --danger is the window's one danger red under its theme name
// --diff-removed (ADR-0102, docs/ux/visual-language.md).
const here = dirname(fileURLToPath(import.meta.url));
const shell = readFileSync(join(here, '../../../desktop/ui/shell.css'), 'utf8');
const tokens = readFileSync(join(here, '../design/tokens.css'), 'utf8');

type Scheme = 'dark' | 'light';

// Reads the custom properties per scheme: dark is anything outside `@media (prefers-color-scheme: light)` and outside a
// `[data-theme='light']` block; light is inside either. Only the two files' own shapes matter: a top-level `:root` block is dark,
// a light media query or light theme block is light.
function schemeTokens(css: string): Record<Scheme, Map<string, string>> {
  const out: Record<Scheme, Map<string, string>> = { dark: new Map(), light: new Map() };
  let braceDepth = 0;
  let mediaOpen: number | null = null;
  let lightBlockOpen: number | null = null;
  for (const line of css.split('\n')) {
    const opens = (line.match(/{/g) ?? []).length;
    const closes = (line.match(/}/g) ?? []).length;
    const [, name, value] = line.match(/^\s*(--[\w-]+):\s*([^;]+);/) ?? [];
    if (name && value) out[mediaOpen !== null || lightBlockOpen !== null ? 'light' : 'dark'].set(name, value.trim());
    braceDepth += opens - closes;
    if (mediaOpen !== null && braceDepth < mediaOpen) mediaOpen = null;
    if (lightBlockOpen !== null && braceDepth < lightBlockOpen) lightBlockOpen = null;
    if (mediaOpen === null && /@media[^{]*prefers-color-scheme:\s*light/.test(line) && opens > 0) mediaOpen = braceDepth;
    if (lightBlockOpen === null && /\[data-theme='light'\]/.test(line) && opens > 0) lightBlockOpen = braceDepth;
  }
  return out;
}

// The shell names the danger colour for its own use; tokens.css names it as the content colour it is.
const aliases: Record<string, string> = { '--danger': '--diff-removed' };

// The shell's English fallback copies locales/en/desktop.ftl by hand (the way shell.css copies tokens.css): this keeps that copy
// honest too (agent-272's read of t-11056). The key→id table lives in the app's main.rs (CONNECT_WORDS); the two words that name
// another Agora are rendered separately there, and the FTL's `{ $hub }` becomes `{hub}` in the page.
const mainRust = readFileSync(join(here, '../../../desktop/src-tauri/src/main.rs'), 'utf8');
const enFile = readFileSync(join(here, '../../../../locales/en/desktop.ftl'), 'utf8');
const shellJs = readFileSync(join(here, '../../../desktop/ui/shell.js'), 'utf8');

function enFallback(source: string): Record<string, string> {
  const start = source.indexOf('const EN = {');
  const end = source.indexOf('\n};', start);
  const out: Record<string, string> = {};
  for (const line of source.slice(start, end).split(/\r?\n/)) {
    const [, key, single, double] = line.match(/^\s{2}(\w+): (?:'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)"),?$/) ?? [];
    if (key && (single !== undefined || double !== undefined)) {
      out[key] = (single ?? double ?? '')
        .replace(/\\u([0-9a-fA-F]{4})/g, (_, hex) => String.fromCharCode(parseInt(hex, 16)))
        .replace(/\\'/g, "'")
        .replace(/\\"/g, '"');
    }
  }
  return out;
}

function connectWordsIds(source: string): Record<string, string> {
  const start = source.indexOf('const CONNECT_WORDS');
  const end = source.indexOf('\n];', start);
  const out: Record<string, string> = {};
  for (const [, key, id] of source.slice(start, end).matchAll(/\(\s*"(\w+)",\s*"([\w-]+)",?\s*\)/g)) {
    if (key && id) out[key] = id;
  }
  return out;
}

function fileWords(source: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const line of source.split('\n')) {
    const [, id, text] = line.match(/^(desktop-connect-[\w-]+) = (.+)$/) ?? [];
    if (id && text) out[id] = text;
  }
  return out;
}

it('the shell\u2019s English fallback says what the English file says', () => {
  const en = enFallback(shellJs);
  const ids = connectWordsIds(mainRust);
  const file = fileWords(enFile);
  expect(Object.keys(en).length).toBeGreaterThan(25);
  for (const [key, value] of Object.entries(en)) {
    const id = key === 'askedother' ? 'desktop-connect-askedother' : key === 'useother' ? 'desktop-connect-useother' : ids[key];
    expect(id, `${key} has an id`).toBeDefined();
    const fileText = (id !== undefined && file[id]) || '';
    expect(value, key).toBe(fileText.replace('{ $hub }', '{hub}'));
  }
  // Every word the page reads has a fallback line.
  for (const key of Object.keys(ids)) expect(en[key], key).toBeDefined();
});

it('the connect screen wears the window\u2019s tokens in both schemes', () => {
  const shellTokens = schemeTokens(shell);
  const tokensTokens = schemeTokens(tokens);
  expect(shellTokens.dark.size).toBeGreaterThan(8);
  expect(shellTokens.light.size).toBeGreaterThan(8);
  for (const scheme of ['dark', 'light'] as const) {
    for (const [name, value] of shellTokens[scheme]) {
      const source = tokensTokens[scheme].get(aliases[name] ?? name);
      expect(source, `${scheme} ${name}`).toBe(value);
    }
  }
});
