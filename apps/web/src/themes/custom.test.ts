import { describe, expect, it } from 'vitest';
import { customOf, customParts, customTheme, customVar, isCustom, solid, type Custom } from './custom';
import { deriveColours } from './derived';
import { mix, roleColours } from './tints';
import { applyTheme, BUILT_IN, contrast } from './tokens';

const HARD: readonly Custom[] = ['#ffff00', '#ffffff', '#000000', '#ff0000', '#808080', '#777777', '#1f8fff'];

describe('a custom colour', () => {
  it('is exactly #rrggbb in lower case, and what is typed is brought to it', () => {
    for (const c of ['#fff', '#FFFFFF', 'ffffff', '#fffffff', 'red', '#ffffff;', 'var(--x)', '#ffffff\n', '', 1, null]) expect(isCustom(c), String(c)).toBe(false);
    expect(isCustom('#1f8fff')).toBe(true);
    expect([customOf(' 1F8FFF '), customOf('#1F8fff'), customOf('#fff'), customOf('teal')]).toEqual(['#1f8fff', '#1f8fff', undefined, undefined]);
  });

  it('has black or white words with 4.5:1 on a head filled with it, at rest and under the pointer, for every sort of colour', () => {
    const steps = [0, 51, 102, 119, 128, 153, 204, 255].map((n) => n.toString(16).padStart(2, '0'));
    for (const r of steps) for (const g of steps) for (const b of steps) {
      const c = `#${r}${g}${b}` as Custom;
      const { ink, lift } = solid(c);
      expect(contrast(ink, c), c).toBeGreaterThanOrEqual(4.5);
      expect(contrast(ink, lift), `${c} hovered`).toBeGreaterThanOrEqual(contrast(ink, c));
    }
  });

  for (const theme of BUILT_IN) {
    it(`${theme.id}: its lines and marks have 3:1, its words 4.5:1, and what is written over a tint of it stays readable`, () => {
      const t = theme.tokens;
      const d = deriveColours(t, theme.scheme);
      const grounds = [t['surface-0'], t['surface-1'], t['surface-2'], d.ground, d.inset, d.side];
      const roles = Object.values(roleColours(t, theme.scheme));
      for (const c of HARD) {
        const p = customParts(c, t, theme.scheme);
        for (const bg of grounds) {
          expect(contrast(p.mark, bg), `${c} mark on ${bg}`).toBeGreaterThanOrEqual(3);
          expect(contrast(p.word, bg), `${c} word on ${bg}`).toBeGreaterThanOrEqual(4.5);
        }
        for (const strength of [p.soft, p.pane]) {
          if (strength === '0%') continue; // the plain surface
          const bg = mix(c, Number.parseFloat(strength) / 100, t['surface-1']);
          for (const fg of [t.text, t['text-muted']]) expect(contrast(fg, bg), `${c} ${fg} on its tint`).toBeGreaterThanOrEqual(4.5);
          for (const fg of [p.mark, ...roles]) expect(contrast(fg, bg), `${c} ${fg} on its tint`).toBeGreaterThanOrEqual(3);
        }
      }
    });
  }

  it('stays as it is where it is readable', () => {
    const dark = BUILT_IN.find((t) => t.id === 'dark')!;
    expect(customParts('#ffff00', dark.tokens, 'dark')).toMatchObject({ mark: '#ffff00', word: '#ffff00' });
    expect(customParts('#000000', dark.tokens, 'dark').mark).not.toBe('#000000');
  });

  it('is worked out once, and again when the theme changes', () => {
    const vars = new Map<string, string>();
    let writes = 0;
    const root = { dataset: {}, style: { setProperty: (k: string, v: string) => { if (k.startsWith('--c-ffff01')) writes += 1; vars.set(k, v); }, removeProperty: (k: string) => vars.delete(k) } };
    const [dark, light] = ['dark', 'light'].map((id) => BUILT_IN.find((t) => t.id === id)!);
    applyTheme(root, dark!);
    expect(customVar('#ffff01', 'mark')).toBe('var(--c-ffff01-mark, #ffff01)');
    const first = vars.get('--c-ffff01-mark');
    for (let i = 0; i < 50; i++) customVar('#ffff01', 'word');
    expect(writes).toBe(4);
    applyTheme(root, light!);
    expect(writes).toBe(8);
    expect(vars.get('--c-ffff01-mark')).not.toBe(first);
    customTheme(root, dark!.tokens, 'dark');
    expect(vars.get('--c-ffff01-mark')).toBe(first);
  });
});
