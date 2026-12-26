// ADR-0024 Amendment D, slice N2e-6: Nightfall's panes in the Agents place. Each pane is a soft card on the canvas, set apart by space,
// and the agent's screen is the inset with no line. These rules are what hold it: they draw only in a canvas window, step aside for a
// theme's own pane choices, never touch the terminal itself, and bring the lines back with more contrast and forced colours.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { readStyles } from '../design/readStyles';

const css = readFileSync('src/shell/shell.css', 'utf8').replace(/\r\n/g, '\n');
const at = css.indexOf("/* Nightfall's panes (ADR-0024 Amendment D, slice N2e-6");
const block = css.slice(at);
const CANVAS = ":root:not([data-layout='flat'])";
const THEME_FREE = ":root:not([data-layout='flat'], [data-pane-gaps], [data-pane-borders], [data-tab-bar='bottom'])";
const flat = block.replace(/\/\*[\s\S]*?\*\//g, '');
// Each rule's selector list and body (an @media's rules included), comments dropped.
const rules = [...flat.matchAll(/([^{}@]+)\{([^{}]*)\}/g)].map((m) => ({ sel: (m[1] ?? '').trim(), body: m[2] ?? '' }));
const body = (sel: string) => rules.find((r) => r.sel === sel)?.body ?? '';

describe("Nightfall's panes", () => {
  it('is the last block of shell.css, with rules in it', () => {
    expect(at).toBeGreaterThan(-1);
    expect(rules.length).toBeGreaterThanOrEqual(7);
  });

  it('draws only in a canvas window, and only in the main area', () => {
    for (const { sel } of rules) for (const one of sel.split(/,(?![^()]*\))/)) {
      expect(one.trim().startsWith(CANVAS) || one.trim().startsWith(THEME_FREE), one.trim()).toBe(true);
      expect(one, one.trim()).toContain('.shell-main ');
    }
  });

  it("leaves a theme's own pane spacing, lines and bottom bars alone", () => {
    for (const { sel } of rules) expect(sel.startsWith(THEME_FREE), sel).toBe(true);
  });

  it('sets the panes apart by space over the canvas, each a card with large corners', () => {
    const root = body(`${THEME_FREE} .shell-main [data-layout-root][data-tiled]`);
    expect(root).toContain('--pane-split: var(--space-2)');
    expect(root).toContain('background: transparent');
    expect(body(`${THEME_FREE} .shell-main .pane-body`)).toContain('background: var(--color-card)');
    expect(body(`${THEME_FREE} .shell-main .pane-bar`)).toContain('border-start-start-radius: var(--radius-l)');
    expect(body(`${THEME_FREE} .shell-main .pane-bar`)).toContain('border-bottom-color: var(--pane-bar-line, var(--edge))');
  });

  it('draws the bar and the body in one tone, so no seam reads as a line between them', () => {
    // The bar is `bg-panebar` (a theme's pane bar colour, else surface-1); the body is the card tone, which the canvas's main area bases
    // on surface-1 too. A theme that colours either one makes that choice for its own window.
    const app = readStyles();
    expect(app).toContain('--color-panebar: var(--pane-bar-surface, var(--surface-1));');
    expect(app).toContain('--color-card: var(--cards-surface, var(--card-base, var(--surface-1)));');
    expect(css).toMatch(/:root:not\(\[data-layout='flat'\]\) \.shell-main \{\n  --card-base: var\(--surface-1\);/);
  });

  it("frames the agent's screen with the edge, never the terminal itself", () => {
    expect(body(`${THEME_FREE} .shell-main .agent-screen`)).toContain('border-color: var(--edge)');
    expect(flat).not.toMatch(/xterm|terminal-host/);
    expect(flat).not.toMatch(/filter|backdrop-filter/);
  });

  it('outlines each card again with more contrast or forced colours, leaving the bar its focus shadow', () => {
    expect(flat).toContain('@media (prefers-contrast: more) or (forced-colors: active) {');
    const ring = body(`${THEME_FREE} .shell-main :is(.pane-bar, .pane-body)`);
    expect(ring).toContain('outline: var(--line-width, 1px) solid var(--edge)');
    expect(flat).not.toMatch(/\.pane-bar[^{]*\{[^}]*box-shadow/);
  });
});
