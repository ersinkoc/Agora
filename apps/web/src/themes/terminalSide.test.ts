// t-17934: a terminal that is always dark (or light) while the window is in the other scheme.
import { describe, expect, it } from 'vitest';
import { terminalTheme } from '../terminal/palette';
import { ANSI, TERMINAL_KEYS, TERMINAL_SIDE_VARS, terminalVar } from './look';
import { CHOICE_KEY, createThemeStore, type Mode } from './store';
import { BUILT_IN, DEFAULT_THEME, type Scheme, contrast, hasScheme, looksOf } from './tokens';

const NAMES = [...TERMINAL_KEYS.map(terminalVar), ...TERMINAL_SIDE_VARS];

function page(mode: Mode, choice?: Partial<Record<Scheme, string>>) {
  const vars = new Map<string, string>();
  const kept = new Map<string, string>(choice ? [[CHOICE_KEY, JSON.stringify(choice)]] : []);
  const root = { style: { setProperty: (n: string, v: string) => { vars.set(n, v); }, removeProperty: (n: string) => vars.delete(n) }, dataset: {} as Record<string, string | undefined> };
  let want: 'window' | Scheme = 'window';
  const store = createThemeStore({ root, terminalColours: () => want, kv: { getItem: (k) => kept.get(k) ?? null, setItem: (k, v) => { kept.set(k, v); }, removeItem: (k) => { kept.delete(k); } } });
  store.setMode(mode);
  const drawn = () => terminalTheme((n) => vars.get(n) ?? '', false);
  return { vars, store, drawn, want: (w: 'window' | Scheme) => { want = w; store.apply(); }, own: () => NAMES.filter((n) => vars.has(n)) };
}
const theme = (id: string) => { const t = BUILT_IN.find((x) => x.id === id); if (!t) throw new Error(id); return t; };

describe('the terminal in the other scheme than the window (t-17934)', () => {
  it('draws the other side whole, and leaves nothing behind when it follows the window again', () => {
    for (const [mode, other] of [['light', 'dark'], ['dark', 'light']] as const) {
      const p = page(mode);
      expect(p.own()).toEqual([]);
      p.want(other);
      expect(p.own()).toEqual(NAMES);
      const tokens = looksOf(theme(DEFAULT_THEME[other]))[other]!.tokens;
      const drawn = p.drawn();
      expect(drawn).toMatchObject({ background: tokens['surface-0'], foreground: tokens.text, cursor: tokens.accent, red: ANSI[other][1], brightWhite: ANSI[other][15] });
      expect(p.vars.get('--terminal-accent')).toBe(tokens.accent);
      // The window's own colours are not touched.
      expect(p.vars.get('--surface-0')).toBeUndefined();
      p.want(mode);
      expect(p.own()).toEqual([]);
      p.want(other);
      p.want('window');
      expect(p.own()).toEqual([]);
    }
  });

  it('keeps its own side when the window changes scheme', () => {
    const p = page('light');
    p.want('dark');
    const dark = p.drawn();
    p.store.setMode('dark');
    expect(p.own()).toEqual([]);
    p.store.setMode('light');
    expect(p.drawn()).toEqual(dark);
  });

  it('is readable for every built-in theme, from the theme itself or, without that side, the one the person chose for it', () => {
    for (const t of BUILT_IN) for (const mode of ['dark', 'light'] as const) {
      if (!hasScheme(t, mode)) continue;
      const other = mode === 'dark' ? 'light' : 'dark';
      const chosen = BUILT_IN.filter((x) => hasScheme(x, other)).at(-1)!;
      const p = page(mode, { [mode]: t.id, [other]: chosen.id });
      p.want(other);
      const drawn = p.drawn();
      const from = looksOf(hasScheme(t, other) ? t : chosen)[other]!;
      expect(drawn.background, `${t.id} ${mode}`).toBe(from.terminal.background ?? from.tokens['surface-0']);
      expect(contrast(drawn.foreground, drawn.background), `${t.id} ${mode}`).toBeGreaterThanOrEqual(4.5);
    }
  });
});
