import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import vectorsText from './derived.vectors.json?raw';
import { DERIVED_NAMES, type DeriveInput, brandOf, deriveColours, mixHex, oklch } from './derived';
import { readTheme, writeTheme } from './file';
import { LATE_CHROME } from './look';
import { BUILT_IN, DERIVED, applyTheme, baseTokens, contrast, cssVariables } from './tokens';

// ADR-0113 amendment of 2026-12-20: six colours no theme sets, derived from the surfaces and the accent.
describe('derived colours', () => {
  it('give the vectors both clients are held to', () => {
    for (const v of JSON.parse(vectorsText) as { name: string; scheme: 'dark' | 'light'; flat: boolean; input: DeriveInput; derived: Record<string, string> }[]) {
      expect(deriveColours(v.input, v.scheme, v.flat), `${v.name} ${v.scheme}`).toEqual(v.derived);
    }
  });

  it('mix in sRGB as written, rounding half up', () => {
    expect(mixHex('#000000', '#ffffff', 0.5)).toBe('#808080');
    expect(mixHex('#0b0d16', '#06070c', 0.5)).toBe('#090a11');
    expect(oklch('#ffffff')[0]).toBeCloseTo(1, 4);
  });

  it('keep white readable on both brand ends, whatever the accent', () => {
    for (const accent of ['#ffffff', '#000000', '#ffd60a', '#66e5ff', '#e5e5e5', '#8c7dff', '#5145e6', '#9a4a1f', '#ff0000', '#00ff00']) {
      const b = brandOf(accent);
      expect(contrast('#ffffff', b.from), `${accent} from`).toBeGreaterThanOrEqual(4.5);
      expect(contrast('#ffffff', b.to), `${accent} to`).toBeGreaterThanOrEqual(4.5);
    }
  });

  it('are what tokens.css draws for Dark and Light', () => {
    // A Windows checkout (core.autocrlf) has CRLF line ends; the selectors below are written with LF.
    const css = readFileSync('src/design/tokens.css', 'utf8').replace(/\r\n/g, '\n');
    const block = (selector: string) => { const i = css.indexOf(selector); return css.slice(i, css.indexOf('}', i)); };
    for (const [scheme, src] of [['dark', block(":root,\n[data-theme='dark']")], ['light', block("[data-theme='light']")], ['light', block(':root:not([data-theme])')]] as const) {
      const d = deriveColours(baseTokens(scheme), scheme);
      for (const n of DERIVED_NAMES) expect(new RegExp(`--${n}:\\s*([^;]+);`).exec(src)?.[1]?.trim(), `${scheme} --${n}`).toBe(d[n]);
    }
  });

  it('are set with every other theme, flat for High contrast and a flat layout', () => {
    const slate = BUILT_IN.find((t) => t.id === 'slate');
    if (!slate) throw new Error('slate');
    const vars = cssVariables(slate, 'dark');
    for (const n of DERIVED_NAMES) expect(vars[`--${n}`], n).toMatch(/^#[0-9a-f]{6}$/);
    const flat = cssVariables(slate, 'dark', true);
    expect([flat['--ground'], flat['--brand-from'], flat['--on-brand']]).toEqual([slate.tokens['surface-0'], slate.tokens.accent, slate.tokens['on-accent']]);
  });

  it('are refused in a file, which names what they follow from', () => {
    for (const n of DERIVED_NAMES) expect(DERIVED[n], n).toBeDefined();
    const r = readTheme({ 'agora-theme': 2, name: 'Mine', dark: { tokens: { ground: '#000000', 'brand-from': '#123456' } } });
    expect(r.ok).toBe(false);
    if (!r.ok) {
      expect(r.issues).toContainEqual({ code: 'derived-token', token: 'ground', base: 'surface-0' });
      expect(r.issues).toContainEqual({ code: 'derived-token', token: 'brand-from', base: 'accent' });
    }
  });
});

it('High contrast draws the flat window, also its brand and ground', () => {
  const vars = new Map<string, string>();
  const root = { style: { setProperty: (k: string, v: string) => { vars.set(k, v); }, removeProperty: (k: string) => vars.delete(k) }, dataset: {} as Record<string, string | undefined> };
  const hc = BUILT_IN.find((t) => t.id === 'high-contrast');
  if (!hc) throw new Error('high-contrast');
  applyTheme(root, hc, 'dark');
  expect([root.dataset.layout, root.dataset.glow]).toEqual(['flat', 'none']);
  expect([vars.get('--ground'), vars.get('--brand-from'), vars.get('--on-brand')]).toEqual([hc.tokens['surface-0'], hc.tokens.accent, hc.tokens['on-accent']]);
  // Dark itself is drawn by tokens.css: nothing inline, no attribute.
  const plain = { style: { setProperty: () => {}, removeProperty: () => {} }, dataset: {} as Record<string, string | undefined> };
  applyTheme(plain, BUILT_IN[0] as (typeof BUILT_IN)[number], 'dark');
  expect(plain.dataset.layout).toBeUndefined();
});

describe('the late chrome words', () => {
  it('are written only off their default, so an older window reads every other theme', () => {
    for (const b of BUILT_IN) {
      const file = writeTheme(b, 'x') as { chrome: Record<string, unknown> };
      for (const n of LATE_CHROME) expect(file.chrome[n], `${b.id} ${n}`).toBeUndefined();
    }
    const r = readTheme({ 'agora-theme': 2, name: 'Flat', inherits: 'dark', chrome: { layout: 'flat', glow: 'none' } });
    if (!r.ok) throw new Error(JSON.stringify(r.issues));
    expect(r.theme.chrome?.layout).toBe('flat');
    const file = writeTheme(r.theme, 'Flat') as { chrome: Record<string, unknown> };
    expect([file.chrome.layout, file.chrome.glow]).toEqual(['flat', 'none']);
    const back = readTheme(file);
    expect(back.ok && back.theme.chrome).toEqual(r.theme.chrome);
  });
});
