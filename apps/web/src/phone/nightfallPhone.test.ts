// ADR-0024 Amendment D, slice N7a: Nightfall on the phone. The block draws only where the window is not flat, so Classic and High
// contrast keep the framed phone whole; its lines are the theme's edge (none in Nightfall, the border again under `prefers-contrast:
// more` and in forced colours), never taken away; and the bar's current place is the brand's gradient.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { readStyles } from '../design/readStyles';

const css = readFileSync('src/phone/phone.css', 'utf8').replace(/\r\n/g, '\n');
const at = css.indexOf('/* Nightfall on the phone');
const block = css.slice(at);
const GUARD = ":root:not([data-layout='flat'])";
// Each rule's selector list and body, comments dropped.
const rules = [...block.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/([^{}]+)\{([^{}]*)\}/g)].map((m) => ({ sel: (m[1] ?? '').trim(), body: m[2] ?? '' }));

describe('Nightfall on the phone', () => {
  it('is the last block of phone.css, with rules in it', () => {
    expect(at).toBeGreaterThan(-1);
    expect(rules.length).toBeGreaterThan(10);
  });

  it('draws only where the window is not flat', () => {
    // Split the list at its own commas, not at those inside `:is(…)`.
    for (const { sel } of rules) for (const one of sel.split(/,(?![^()]*\))/)) expect(one.trim().startsWith(GUARD), one.trim()).toBe(true);
  });

  it("keeps every line as the theme's edge, not none", () => {
    for (const { sel, body } of rules) {
      expect(body, sel).not.toMatch(/border(-[a-z-]+)?:\s*(0|none)\b/);
      expect(body, sel).not.toMatch(/border(-[a-z-]+)?-color:\s*transparent/);
      expect(body, sel).not.toMatch(/border[a-z-]*:\s*[^;]*var\(--border/);
      for (const m of body.matchAll(/border(-[a-z-]+)?-color:\s*([^;]+)/g)) expect((m[2] ?? '').trim(), sel).toBe('var(--edge)');
    }
    for (const part of ['.phone__top', '.phone__bottom', '.phone-list', '.phone-list > li:where(:not(:first-child))', '.phone-card', '.phone-tools .kit-btn',
      '.phone-note', '.phone-helpers > *', '.phone-dock']) {
      expect(rules.some((r) => r.sel === `${GUARD} ${part}` && /border(-[a-z]+)?-color:\s*var\(--edge\)/.test(r.body)), part).toBe(true);
    }
  });

  it("keeps a request's amber line where more contrast is asked for", () => {
    expect(block).toContain("@media not ((prefers-contrast: more) or (forced-colors: active)) {\n  " + GUARD
      + " :is(.phone-list--needs, .phone-card--slab, .phone-req .kit-callout) { border-color: var(--edge); }\n}");
  });

  it("keeps a folded request's amber line where more contrast is asked for (N7b)", () => {
    expect(block).toContain("@media not ((prefers-contrast: more) or (forced-colors: active)) {\n  " + GUARD
      + " .phone-fold__btn { border-color: var(--edge); }\n}");
  });

  it("gives the phone the window's chat: app.css holds none of it back (N7b)", () => {
    const app = readStyles();
    expect(app).not.toMatch(/\.phone\s*\{[^}]*--(chat-edge|personentry-edge|chat-stack-gap)/);
    expect(app).not.toMatch(/:not\(\.phone \*\)\s*\{\s*border-radius: var\(--radius-full\)/);
    expect(app).not.toMatch(/\.phone \.chat-send/);
  });

  it("draws the bar's current place as the brand's gradient, and leaves the buttons to the kit", () => {
    const gradient = /background:\s*linear-gradient\(135deg, var\(--brand-from\), var\(--brand-to\)\);\s*color:\s*var\(--on-brand\)/;
    expect(rules.find((r) => r.sel === `${GUARD} .phone__nav[aria-current='page'] > span.relative`)?.body).toMatch(gradient);
    // A request's Review is the kit's primary button, which is the gradient on every canvas screen (N2e-2): one source.
    expect(block).not.toContain('kit-btn--primary');
  });

  it('gives every place the same tile, so the labels share a line whichever place is current', () => {
    const tiles = rules.filter((r) => /padding/.test(r.body));
    expect(tiles.map((r) => r.sel)).toEqual([`${GUARD} .phone__nav > span.relative`]);
  });
});
