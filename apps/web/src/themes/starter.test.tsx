// @vitest-environment jsdom
// Starter themes (roadmap M5.2): well-known palettes shipped as theme files of format 2. Each file passes the same reader as any theme
// with no problem and no warning, the picker lists them in their own group, choosing one behaves like choosing a built-in theme, and
// their licences are noted.
import { readFileSync, readdirSync } from 'node:fs';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import { deserialise, readTheme, writeTheme } from './file';
import { issueText, themeName } from './messages';
import { starterNames, starterTheme, starterThemes, STARTER_FILES } from './starter';
import { createThemeStore, loadState, themeStore } from './store';
import { ThemeEditor, themeGroups } from './ThemeEditor';
import { BUILT_IN, type Scheme, hasScheme, schemesOf } from './tokens';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const STARTER = starterThemes();
// The card looks the starters suggest (t-11470 step 5, build step 3).
const CARDS: Record<string, unknown> = { aurora: { frame: 'aura', fill: 'tinted', logo: 'small' }, lagoon: { fill: 'agent-colour', logo: 'small' } };

// Paths from apps/web, where the tests run (jsdom has no file URL for this module).
const FOLDER = 'src/themes/starter';
const read = (p: string) => readFileSync(p, 'utf8').replace(/\r\n/g, '\n');

function memory(init: Record<string, string> = {}) {
  const m = new Map(Object.entries(init));
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => { m.set(k, v); }, removeItem: (k: string) => { m.delete(k); }, m };
}

describe('the starter theme files', () => {
  it('are every file in starter/, each read with no problem and no warning', () => {
    const files = readdirSync(FOLDER).filter((f) => f.endsWith('.json')).sort();
    expect(STARTER_FILES.map((f) => `${f.id}.json`).sort()).toEqual(files);
    for (const f of STARTER_FILES) {
      expect(f.text.replace(/\r\n/g, '\n'), f.id).toBe(read(`${FOLDER}/${f.id}.json`));
      const r = deserialise(f.text);
      expect(r.ok ? (r.warnings ?? []).map(issueText) : r.issues.map(issueText), f.id).toEqual([]);
      expect(r.ok && r.warnings, f.id).toBeFalsy();
    }
    expect(STARTER).toHaveLength(STARTER_FILES.length);
    expect(BUILT_IN.length + STARTER.length).toBeGreaterThanOrEqual(30);
  });

  it('are format 2, name their palette, set only colours (Classic also its corners and flat layout, Aurora and Lagoon a card look), and read back the same when exported', () => {
    for (const f of STARTER_FILES) {
      const value = JSON.parse(f.text) as Record<string, unknown>;
      expect(value['agora-theme'], f.id).toBe(2);
      const allowed = ['agora-theme', 'name', 'dark', 'light', ...(f.id === 'classic' ? ['shape', 'chrome'] : []), ...(CARDS[f.id] ? ['card'] : [])];
      expect(Object.keys(value).filter((k) => !allowed.includes(k)), f.id).toEqual([]);
      expect(String(value.name).startsWith(f.source.project), f.id).toBe(true);
      const theme = STARTER.find((s) => s.id === `starter-${f.id}`)!;
      const again = readTheme(writeTheme(theme, theme.name));
      expect(again.ok && again.theme.looks, f.id).toEqual(theme.looks);
    }
  });

  // t-11470 step 5, build step 3 (ADR-0113 amendment of 2026-12-20): two of the project's own palettes suggest a card look, one in each
  // scheme, so "Follow the theme" has something to follow; the third-party palettes stay colours only. The words are held here.
  it('Aurora and Lagoon suggest a card look, read as written and kept on export; no other starter has one', () => {
    for (const s of STARTER) expect(s.card, s.id).toEqual(CARDS[s.id.replace(/^starter-/, '')]);
    for (const id of Object.keys(CARDS)) {
      const s = STARTER.find((x) => x.id === `starter-${id}`)!;
      expect(schemesOf(s), id).toEqual([id === 'aurora' ? 'dark' : 'light']);
      const again = readTheme(writeTheme(s, s.name));
      expect(again.ok && again.theme.card, id).toEqual(CARDS[id]);
    }
  });

  it('keeps one card block object for the chosen starter, so the cards that follow it are drawn once', () => {
    const store = createThemeStore({ kv: memory({ 'agora.theme': 'dark' }) });
    store.choose('starter-aurora');
    const card = store.active().card;
    expect(card).toEqual(CARDS.aurora);
    expect(store.active().card).toBe(card);
    store.systemChanged();
    store.reload();
    expect(store.active().card).toBe(card);
  });

  // ADR-0113's amendment of 2026-12-20: Classic keeps the window as it was before Nightfall, in one click. Its values are frozen here,
  // not read from the built-ins, which moved on.
  it('Classic holds the colours and corners from before Nightfall, flat and without the glow', () => {
    const c = STARTER.find((s) => s.id === 'starter-classic')!;
    expect(schemesOf(c)).toEqual(['dark', 'light']);
    const dark = c.looks!.dark!.tokens;
    const light = c.looks!.light!.tokens;
    expect([dark['surface-0'], dark['surface-1'], dark['surface-2'], dark.border, dark.text, dark['text-muted'], dark.accent, dark['on-accent']])
      .toEqual(['#0b0b10', '#13131b', '#1a1a24', '#242432', '#ededf3', '#9f9fb1', '#8b93ff', '#0b0b14']);
    expect([light['surface-0'], light['surface-1'], light['surface-2'], light.border, light.text, light['text-muted'], light.accent, light['on-accent']])
      .toEqual(['#f6f6f9', '#ffffff', '#f0f0f5', '#e1e1ea', '#16161d', '#5a5a6c', '#4f46e5', '#ffffff']);
    expect([dark['radius-xs'], dark['radius-s'], dark['radius-m'], dark['radius-l']]).toEqual(['5px', '8px', '12px', '18px']);
    expect(c.chrome).toMatchObject({ layout: 'flat', glow: 'none' });
  });

  it('are read-only, never a built-in theme a file may inherit, and their ids do not meet the built-in ones', () => {
    for (const s of STARTER) {
      expect(s.builtIn && s.starter, s.id).toBeTruthy();
      expect(s.nameKey, s.id).toBeUndefined();
      expect(BUILT_IN.some((b) => b.id === s.id), s.id).toBe(false);
      const r = readTheme({ 'agora-theme': 2, name: 'x', inherits: s.id });
      expect(r.ok, s.id).toBe(false);
    }
  });

  it('carry third-party licence notices, while original palettes use the project licence', () => {
    const notice = read('../../THIRD_PARTY.md');
    for (const f of STARTER_FILES) {
      if (f.source.licence === 'Apache-2.0' && !['tokyo-night'].includes(f.id)) continue;
      expect(notice, f.id).toContain(f.source.project);
      expect(notice, f.id).toContain(f.source.licence);
    }
    expect(STARTER_FILES.filter((f) => !['catppuccin-mocha', 'dracula', 'gruvbox', 'rose-pine', 'tokyo-night'].includes(f.id)).every((f) => f.source.licence === 'Apache-2.0')).toBe(true);
    expect(notice).toContain('apps/web/src/themes/starter/');
  });
});

describe('choosing a starter theme', () => {
  it('is kept like a built-in choice, fills each scheme it has, and survives a reload', () => {
    const kv = memory();
    const s = createThemeStore({ kv, prefersLight: () => false });
    const gruvbox = STARTER.find((x) => x.id === 'starter-gruvbox')!;
    expect(schemesOf(gruvbox)).toEqual(['dark', 'light']);
    s.choose(gruvbox.id);
    expect(s.state().choice).toEqual({ dark: gruvbox.id, light: gruvbox.id });
    expect(s.active().id).toBe(gruvbox.id);
    expect(loadState(kv).choice).toEqual({ dark: gruvbox.id, light: gruvbox.id });
    // A dark-only one fills the dark slot only.
    const dracula = STARTER.find((x) => x.id === 'starter-dracula')!;
    s.choose(dracula.id);
    expect(s.state().choice).toEqual({ dark: dracula.id, light: gruvbox.id });
    // Customize: a copy of the person's own, both schemes kept.
    const copy = s.copy(gruvbox, 'Gruvbox (mine)');
    expect(copy.ok && schemesOf(copy.theme)).toEqual(['dark', 'light']);
    expect(copy.ok && copy.theme.starter).toBeUndefined();
  });
});

describe('the picker', () => {
  let host: HTMLElement;
  let view: Root;
  beforeEach(() => { setLanguage('en'); localStorage.clear(); themeStore.reload(); host = document.createElement('div'); document.body.append(host); view = createRoot(host); });
  afterEach(() => { act(() => view.unmount()); host.remove(); act(() => { for (const u of themeStore.state().user) themeStore.remove(u.id); themeStore.reset(); }); });

  const listed = (s: Scheme) => {
    const select = host.querySelectorAll('select')[s === 'light' ? 0 : 1] as HTMLSelectElement;
    return [...select.querySelectorAll('optgroup')].map((g) => `${g.label}: ${[...g.querySelectorAll('option')].map((o) => o.textContent).join(', ')}`);
  };

  it('lists the starter themes in their own group under each scheme they have', () => {
    act(() => view.render(<ThemeEditor />));
    expect({ light: listed('light'), dark: listed('dark') }).toMatchInlineSnapshot(`
      {
        "dark": [
          "Built-in: Dark, High contrast, Large text, Slate",
          "Starter themes: Abyss, Aurora, Bonsai, Catppuccin Mocha, Classic, Cobalt, Dracula, Ember, Graphite, Gruvbox, Lavender, Mulberry, Rosé Pine, Tokyo Night, Ultraviolet",
        ],
        "light": [
          "Built-in: Light, Sand",
          "Starter themes: Arctic, Blossom, Classic, Dawn, Gruvbox, Lagoon, Lilac, Meadow, Mint, Parchment, Porcelain, Sepia",
        ],
      }
    `);
    expect(themeGroups(themeStore.themes().filter((x) => hasScheme(x, 'dark'))).map((g) => g.key)).toEqual(['theme-group-built-in', 'theme-group-starter']);
  });

  it('shows a chosen starter theme read-only with where its colours come from, and Customize', () => {
    act(() => themeStore.choose('starter-catppuccin-mocha'));
    act(() => view.render(<ThemeEditor />));
    expect(host.textContent).toContain(t('theme-starter'));
    expect(host.textContent).toContain(t('theme-starter-hint', { project: 'Catppuccin', licence: 'MIT' }));
    expect(host.textContent).not.toContain(t('theme-delete'));
    const customize = [...host.querySelectorAll('button')].find((b) => b.textContent === t('theme-customize')) as HTMLButtonElement;
    act(() => customize.click());
    expect(themeName(themeStore.active())).toBe(t('theme-copy-name', { name: 'Catppuccin Mocha' }));
    expect(listed('dark').at(-1)).toBe(`${t('theme-group-yours')}: ${t('theme-copy-name', { name: 'Catppuccin Mocha' })}`);
  });
});

describe('reading the starter themes on first use (t-10969)', () => {
  it('finds one by its id, as the full list holds it, and nothing for another id', () => {
    for (const theme of STARTER) expect(starterTheme(theme.id)).toBe(theme);
    expect(starterTheme('starter-none')).toBeUndefined();
    expect(starterTheme('user-1')).toBeUndefined();
    expect(starterTheme('dark')).toBeUndefined();
  });

  it("gives the palette's names as the read themes have them, in the picker's order", () => {
    expect(starterNames()).toEqual(STARTER.map((theme) => ({ id: theme.id, name: theme.name })));
  });
});
