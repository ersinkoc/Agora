// Colours a person chose freely (ADR-0113, the amendment of 2026-12-26): any `#rrggbb`, so a head, a line or a mark in one can be
// unreadable on a theme's surfaces. The chosen colour itself is what is stored and shown in its swatch; everywhere else it is drawn
// through variables worked out here, once for each colour and again when the theme changes:
//   --c-<rrggbb>-mark  for lines, dots and icons: 3:1 on every surface (WCAG 1.4.11)
//   --c-<rrggbb>-word  for a name written in it: 4.5:1
//   --c-<rrggbb>-soft  how much of the colour itself goes under words (a tinted head, a mark's tile), so they and the marks on it stay
//                      readable
//   --c-<rrggbb>-pane  the same for a pane's head card
// A colour that is readable as it is stays as it is; another moves towards the theme's own text only as far as it has to.
import { deriveColours } from './derived';
import { DANGER, mix, RAISED_STRENGTH, roleColours, TINT_STRENGTH } from './tints';
import { contrast, type Scheme, type StyleTarget, type Tokens } from './tokens';

export type Custom = `#${string}`;
const HEX = /^#[0-9a-f]{6}$/;
/** The one reader of a chosen colour. What passes goes into CSS, so nothing but `#rrggbb` in lower case does. */
export const isCustom = (c: unknown): c is Custom => typeof c === 'string' && HEX.test(c);

/** What a person typed or picked, as it is stored; undefined when it is no colour. */
export function customOf(text: string): Custom | undefined {
  const c = `#${text.trim().replace(/^#/, '').toLowerCase()}`;
  return isCustom(c) ? c : undefined;
}

export type CustomPart = 'mark' | 'word' | 'soft' | 'pane';
const NAMES: readonly CustomPart[] = ['mark', 'word', 'soft', 'pane'];
const varName = (c: Custom, part: CustomPart) => `--c-${c.slice(1)}-${part}`;

export function customParts(c: Custom, tokens: Tokens, scheme: Scheme): Record<CustomPart, string> {
  const base = tokens['surface-1'];
  const roles = Object.values(roleColours(tokens, scheme));
  const d = deriveColours(tokens, scheme);
  // Each ground at rest and under the pointer (groupTitle.css).
  const both = (bg: string) => [bg, mix(tokens.text, 0.06, bg)];
  const plain = [tokens['surface-0'], base, tokens['surface-2'], d.ground, d.inset, d.side, mix(tokens.text, RAISED_STRENGTH, base)].flatMap(both);
  /** The strongest tint of the colour, up to `most` %, that leaves the words and the states' marks on it readable. */
  const tint = (most: number, words: readonly string[]) => {
    for (let p = most; p > 0; p -= 2) {
      const under = both(mix(c, p / 100, base));
      if (under.every((bg) => [...words, mix(tokens.text, 0.75, bg)].every((fg) => contrast(fg, bg) >= 4.5) && roles.every((fg) => contrast(fg, bg) >= 3))) return p;
    }
    return 0;
  };
  const soft = tint(18, [tokens.text, tokens['text-muted']]);
  const pane = tint(TINT_STRENGTH[scheme] * 100, [tokens.text, tokens['text-muted'], DANGER[scheme]]);
  const towardsText = (min: number, grounds: readonly string[]) => {
    for (let p = 100; p > 0; p -= 5) {
      const shown = p === 100 ? c : mix(c, p / 100, tokens.text);
      if (grounds.every((bg) => contrast(shown, bg) >= min)) return shown;
    }
    return tokens.text;
  };
  return {
    mark: towardsText(3, [...plain, ...[soft, pane].flatMap((p) => both(mix(c, p / 100, base)))]), word: towardsText(4.5, plain), soft: `${soft}%`, pane: `${pane}%`,
  };
}

/** A head filled with the colour: its words in black or white, whichever is read better (one of them always has 4.5:1), and the head
 *  under the pointer, a step away from the words as with the named colours, so they never read worse. */
export function solid(c: Custom): { ink: string; lift: string } {
  const [ink, other] = contrast('#000000', c) >= contrast('#ffffff', c) ? ['#000000', '#ffffff'] : ['#ffffff', '#000000'];
  return { ink, lift: mix(other, 0.14, c) };
}

let on: { root: StyleTarget; tokens: Tokens; scheme: Scheme } | undefined;
const used = new Set<Custom>();
function paint(c: Custom): void {
  if (!on) return;
  const parts = customParts(c, on.tokens, on.scheme);
  for (const n of NAMES) on.root.style.setProperty(varName(c, n), parts[n]);
}
/** A theme is on: every colour drawn so far is worked out for it (themes/tokens.ts `applyTheme`). */
export function customTheme(root: StyleTarget, tokens: Tokens, scheme: Scheme): void {
  on = { root, tokens, scheme };
  for (const c of used) paint(c);
}
/** The variable for a part of a chosen colour, painted at its first use. */
export function customVar(c: Custom, part: CustomPart): string {
  if (!used.has(c)) { used.add(c); paint(c); }
  return `var(${varName(c, part)}${part === 'mark' || part === 'word' ? `, ${c}` : ''})`;
}
