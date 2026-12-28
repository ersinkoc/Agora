// ADR-0024 Amendment D decisions 2 and 3, slice N2e-2: a request card is warm (the "needs you" hue at 7 % over a card) with no outline,
// its change in the inset, and the primary button (Allow, Review) carries the brand gradient. All of it only on a canvas; the outlines
// come back under `prefers-contrast: more`, and a flat window (Classic, High contrast) keeps today's card and accent button.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { deriveColours } from '../themes/derived';
import { BUILT_IN, contrast } from '../themes/tokens';
import { readStyles } from './readStyles';

const read = (p: string) => readFileSync(p, 'utf8').replace(/\r\n/g, '\n');
const shell = read('src/shell/shell.css');
const app = readStyles();
const block = (() => {
  const at = shell.indexOf("Nightfall's request card");
  expect(at).toBeGreaterThan(-1);
  // The block ends where the next comment-headed block starts, so a later rule elsewhere in the file is not read as its own.
  const rest = shell.slice(at);
  const end = rest.indexOf('\n\n/*');
  return end === -1 ? rest : rest.slice(0, end);
})();

describe("Nightfall's request card", () => {
  it('is warm at 7 % over a card, on the desktop shell only', () => {
    expect(block).toContain(":root:not([data-layout='flat']) .shell :is(.needs-page__card, .approval-req.kit-callout, .home-asks__cards > .pair-card) {");
    expect(block).toContain('color-mix(in oklab, var(--state-needs-you) 7%, var(--surface-0))');
    expect(block).toContain('.needs-page__card .approval-diff__part { background: var(--inset); }');
  });

  it('drops its outline only where contrast is not asked for more', () => {
    // The app's own condition for more contrast (`app.css`): asked for, or colours forced.
    const more = block.indexOf('@media not ((prefers-contrast: more) or (forced-colors: active))');
    // The theme's edge (none on a canvas), not a literal none; with more contrast asked for, the rule is off and today's lines stay.
    expect(block).toContain('.needs-page__card .approval-diff__part) { border-color: var(--edge); }');
    expect(more).toBeGreaterThan(-1);
    for (const [i, line] of block.split('\n').entries()) {
      if (/border-color:/.test(line)) expect(block.split('\n').slice(0, i).join('\n').length, line).toBeGreaterThan(more);
    }
  });

  it('draws the primary button in the brand gradient on a canvas, readable on both ends', () => {
    expect(app).toContain(":root:not([data-layout='flat']) .kit-btn--primary { background: linear-gradient(135deg, var(--brand-from), var(--brand-to)); color: var(--on-brand); }");
    // With colours forced, the image goes and the system's button colours stand alone (a forced fill under a kept gradient could
    // leave the ink on the wrong ground).
    expect(app).toContain("@media (forced-colors: active) { :root:not([data-layout='flat']) .kit-btn--primary { background-image: none; } }");
    for (const theme of BUILT_IN.filter((t) => t.id !== 'contrast')) {
      const d = deriveColours(theme.tokens, theme.scheme);
      for (const end of [d['brand-from'], d['brand-to']]) expect(contrast(d['on-brand'], end), theme.id).toBeGreaterThanOrEqual(4.5);
    }
  });

  // The "needs you" hue is never text on the warm tone: the sidebar's request draws its icon on its own chip (22 % of the hue), and
  // Home's last-minute time is in the page's head, above the card. So the card's floor is its text and its muted text.
  it('keeps the warm card readable: text and muted text on it in every canvas theme', () => {
    for (const theme of BUILT_IN.filter((t) => t.id !== 'contrast')) {
      const card = theme.tokens['surface-0'];
      // 7 % of the needs hue over the card, worked in sRGB: close enough to oklab's mix for a contrast floor with room to spare.
      const mix = (a: string, b: string, p: number) => '#' + [1, 3, 5].map((i) => Math.round(parseInt(a.slice(i, i + 2), 16) * p + parseInt(b.slice(i, i + 2), 16) * (1 - p)).toString(16).padStart(2, '0')).join('');
      const warm = mix(theme.tokens['state-needs-you'], card, 0.07);
      expect(contrast(theme.tokens.text, warm), `${theme.id} text`).toBeGreaterThanOrEqual(4.5);
      expect(contrast(theme.tokens['text-muted'], warm), `${theme.id} muted`).toBeGreaterThanOrEqual(4.5);
    }
  });
});
