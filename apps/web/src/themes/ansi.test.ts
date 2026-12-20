// t-11733: the terminal's default 16 colours are readable on every built-in theme's background of their scheme (WCAG AA, 4.5:1 for
// the terminal's small text). The one colour the background stands in for (black on dark, white on light) is never asked to stand out.
import { describe, expect, it } from 'vitest';
import { ANSI, ANSI_NAMES, backgroundTwin } from './look';
import { BUILT_IN, contrast } from './tokens';

describe('the default terminal palette', () => {
  for (const theme of BUILT_IN) {
    const dark = theme.scheme === 'dark';
    it(`reads at 4.5:1 on ${theme.id}'s background`, () => {
      const background = theme.tokens['surface-0'];
      const low = ANSI_NAMES.flatMap((name, i) => {
        if (name === backgroundTwin(dark)) return [];
        const colour = ANSI[theme.scheme][i] as string;
        const ratio = contrast(colour, background);
        return ratio < 4.5 ? [`${name} ${colour} ${ratio.toFixed(2)}`] : [];
      });
      expect(low).toEqual([]);
    });
  }
});
