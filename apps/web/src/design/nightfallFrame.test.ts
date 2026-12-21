// ADR-0024 Amendment D, slice N2a: Nightfall's frame (the top bar, the places bar, the list beside it, the status bar) stands on the
// derived `ground`, and the right sidebar's panel on `side`. What sits there is read on those colours, in every built-in theme that is
// drawn as a canvas (High contrast is flat by its id: its ground is its surface-0, which its own table already holds).
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { deriveColours } from '../themes/derived';
import { BUILT_IN, contrast } from '../themes/tokens';
import { CANVAS_GAP, canvasInset } from '../shell/nav';

const shell = readFileSync('src/shell/shell.css', 'utf8').replace(/\r\n/g, '\n');

describe("Nightfall's frame", () => {
  for (const theme of BUILT_IN.filter((t) => t.id !== 'contrast')) {
    it(`reads on ${theme.id}'s ground and side`, () => {
      const d = deriveColours(theme.tokens, theme.scheme);
      for (const [name, bg] of [['ground', d.ground], ['side', d.side]] as const) {
        // Words (the crumb, the list, the status line's counts) at 12 to 13 px: 4.5:1. The current place and the bar's icons: 3:1.
        expect(contrast(theme.tokens.text, bg), `${theme.id} text on ${name}`).toBeGreaterThanOrEqual(4.5);
        expect(contrast(theme.tokens['text-muted'], bg), `${theme.id} muted on ${name}`).toBeGreaterThanOrEqual(4.5);
        expect(contrast(theme.tokens.accent, bg), `${theme.id} accent on ${name}`).toBeGreaterThanOrEqual(3);
      }
    });
  }

  it('draws the canvas only where the window is not flat, and counts its gaps where the window measures what fits', () => {
    expect(shell).toContain(":root:not([data-layout='flat']) .shell { --shell-canvas-gap: var(--space-3);");
    expect(CANVAS_GAP).toBe(12); // --space-3
    expect(canvasInset(undefined)).toBe(24);
    expect(canvasInset('canvas')).toBe(24);
    expect(canvasInset('flat')).toBe(0);
  });

  it('keeps the frame free of lines and the glow off where the theme says none', () => {
    const at = shell.indexOf("Nightfall's ground and canvas");
    expect(at).toBeGreaterThan(-1);
    const nightfall = shell.slice(at);
    // Its lines are the theme's edge, not none: under `prefers-contrast: more` the edge is the border again (N3a).
    expect(nightfall).not.toMatch(/border(-[a-z-]+)?-color:\s*transparent/);
    expect(nightfall).toContain(":root:not([data-layout='flat']):not([data-glow='none']) .shell-main");
    expect(nightfall).not.toMatch(/border[a-z-]*:\s*[^;]*var\(--border/);
    expect(nightfall).not.toMatch(/backdrop-filter|filter:\s*blur/);
  });
  it('draws the current place as the brand tile, its name and icon readable on both ends of the gradient (slice N2b)', () => {
    expect(shell).toMatch(/:root:not\(\[data-layout='flat'\]\) \.shell-place\[aria-current\],\n:root:not\(\[data-layout='flat'\]\) \.shell-place__ghost \{[^}]*linear-gradient\(135deg, var\(--brand-from\), var\(--brand-to\)\); color: var\(--on-brand\);/);
    for (const theme of BUILT_IN.filter((x) => x.id !== 'contrast')) {
      const d = deriveColours(theme.tokens, theme.scheme, false);
      for (const end of ['brand-from', 'brand-to'] as const) {
        expect(contrast(d['on-brand'], d[end]), `${theme.id} on-brand on ${end}`).toBeGreaterThanOrEqual(4.5);
      }
    }
  });
});
