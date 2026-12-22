// @vitest-environment jsdom
// ADR-0113 Amendment (t-6699): the second icon set. `lines` stays the default; `rounded` is a closed-list word of format 2 and a chunk of
// its own, drawn once it has loaded and never a blank before.
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import * as icons from '../components/iconSets';
import { Icon } from '../components/Icon';
import { LUCIDE } from '../components/iconSet';
import { TABLER_ROUNDED } from '../components/iconSetRounded';
import { chooseIconSet, currentIconGlyphs } from '../components/iconSets';
import { readTheme, serialise, writeTheme } from './file';
import { CHROME, DEFAULT_CHROME } from './look';
import { applyTheme, baseTokens } from './tokens';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const settle = async () => { await act(async () => { await new Promise((r) => setTimeout(r, 20)); }); };
afterEach(async () => { chooseIconSet(undefined); await settle(); });

describe('the icon sets of a theme', () => {
  it('lists lines first and as the default, then rounded', () => {
    expect(CHROME.icons.values).toEqual(['lines', 'rounded']);
    expect(CHROME.icons.default).toBe('lines');
    expect(DEFAULT_CHROME.icons).toBe('lines');
  });

  it('has a glyph in the new set for every name the window draws, drawn with the same stroke and no paint of its own', () => {
    expect(Object.keys(TABLER_ROUNDED)).toEqual(Object.keys(LUCIDE));
    for (const [name, node] of Object.entries(TABLER_ROUNDED)) {
      expect(node.length, name).toBeGreaterThan(0);
      for (const [, attrs] of node) {
        expect(Object.keys(attrs), name).not.toContain('stroke');
        expect(Object.keys(attrs), name).not.toContain('fill');
      }
    }
  });

  it('is read in format 2 and round-trips; a word no set has refuses the whole theme', () => {
    const file = { 'agora-theme': 2, name: 'Round', inherits: 'slate', chrome: { icons: 'rounded' } };
    const r = readTheme(file);
    expect(r.ok ? r.theme.chrome.icons : r).toBe('rounded');
    if (r.ok) {
      const out = writeTheme(r.theme, 'Round');
      expect((out.chrome as Record<string, unknown>).icons).toBe('rounded');
      const back = readTheme(JSON.parse(serialise(out)));
      expect(back.ok && back.theme.chrome.icons).toBe('rounded');
    }
    const bad = readTheme({ ...file, chrome: { icons: 'emoji' } });
    expect(bad.ok).toBe(false);
    if (!bad.ok) expect(bad.issues.some((i) => i.code === 'bad-field')).toBe(true);
  });

  it('draws lines until the chunk has loaded, then rounded, then lines again after a change back, and lines for a word no set has', async () => {
    chooseIconSet('rounded');
    expect(currentIconGlyphs()).toBeUndefined(); // the chunk is on its way: lines meanwhile
    await settle();
    expect(currentIconGlyphs()).toBe(TABLER_ROUNDED);
    chooseIconSet(undefined);
    expect(currentIconGlyphs()).toBeUndefined();
    chooseIconSet('emoji');
    await settle();
    expect(currentIconGlyphs()).toBeUndefined();
    // A change back before the chunk arrives is not overtaken by it.
    chooseIconSet('rounded');
    chooseIconSet('lines');
    await settle();
    expect(currentIconGlyphs()).toBeUndefined();
  });

  it('redraws the icons that are on screen when the set arrives, and applyTheme tells the window the word', async () => {
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    await act(async () => { root.render(<Icon name="plus" />); });
    const d = () => [...host.querySelectorAll('path')].map((p) => p.getAttribute('d'));
    expect(d()).toEqual(LUCIDE.plus.map(([, a]) => a.d as string));
    const target = { style: { setProperty: () => undefined, removeProperty: () => undefined }, dataset: {} as Record<string, string | undefined> };
    const theme = { tokens: baseTokens('dark'), scheme: 'dark' as const, chrome: { ...DEFAULT_CHROME, icons: 'rounded' as const } };
    await act(async () => { applyTheme(target, theme); await new Promise((r) => setTimeout(r, 20)); });
    expect(target.dataset.icons).toBe('rounded');
    expect(d()).toEqual(TABLER_ROUNDED.plus.map(([, a]) => a.d as string));
    await act(async () => { applyTheme(target, { ...theme, chrome: DEFAULT_CHROME }); });
    expect(target.dataset.icons).toBeUndefined();
    expect(d()).toEqual(LUCIDE.plus.map(([, a]) => a.d as string));
    act(() => root.unmount());
    host.remove();
  });
});

it('skips an unchanged glyph on a parent update and redraws a new name', () => {
  const host = document.createElement('div');
  const root = createRoot(host);
  const reads = vi.spyOn(icons, 'useIconGlyphs');
  try {
    act(() => root.render(<Icon name="close" />));
    const first = host.innerHTML;
    act(() => root.render(<Icon name="close" />));
    expect(reads).toHaveBeenCalledTimes(1);
    act(() => root.render(<Icon name="more" />));
    expect(host.innerHTML).not.toBe(first);
  } finally {
    act(() => root.unmount());
    reads.mockRestore();
  }
});
