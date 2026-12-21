// ADR-0024 Amendment D, move 5 (slice N2e-5): an agent pane's views are the mockup's pill on a canvas window. The chosen view sinks into
// the canvas tone with its word at 650, its ring is the edge (gone with the frame's lines, back with more contrast and forced colours),
// and the head's buttons are 2rem high; the compact bar and a flat window keep today's size and ring.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const css = readFileSync('src/shell/shell.css', 'utf8').replace(/\r\n/g, '\n');
const NIGHTFALL = ":root:not([data-layout='flat'])";
const body = (selector: string) => {
  const at = css.indexOf(`${selector} {`);
  expect(at, selector).toBeGreaterThan(-1);
  const rest = css.slice(at + selector.length + 2);
  return rest.slice(0, rest.indexOf('}'));
};

describe("Nightfall's pane views pill (move 5)", () => {
  it('sinks the chosen view and its sliding ghost into the canvas tone with the edge as its ring', () => {
    const chosen = body(`${NIGHTFALL} .shell-main .pane-views:not([data-sliding]) .pane-head__btn[aria-pressed='true'],\n${NIGHTFALL} .pane-views__ghost`);
    expect(chosen).toContain('background: var(--surface-0);');
    expect(chosen).toContain('box-shadow: 0 0 0 var(--line-width, 1px) var(--edge);');
    expect(body(`${NIGHTFALL} .shell-main .pane-views .pane-head__btn[aria-pressed='true']`)).toContain('font-weight: 650;');
  });

  it('outlines the chosen view in Highlight with colours forced, where the ring and the tones are gone', () => {
    expect(css).toContain("@media (forced-colors: active) {\n  .pane-views:not([data-sliding]) .pane-head__btn[aria-pressed='true'], .pane-views__ghost { outline: var(--line-width, 1px) solid Highlight; outline-offset: -1px; }\n}");
  });

  it("makes the full head's buttons 2rem high, and leaves the compact bar and a flat window as they are", () => {
    expect(body(`${NIGHTFALL} .shell-main .pane-head:not(.pane-head--bar) .pane-head__btn`)).toBe(' height: 2rem; ');
    for (const line of css.split('\n').filter((l) => l.includes('.pane-head__btn') && l.includes('height: 2rem'))) {
      expect(line).toMatch(/^:root:not\(\[data-layout='flat'\]\) \.shell-main \.pane-head:not\(\.pane-head--bar\)/);
    }
  });
});
