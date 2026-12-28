// ADR-0024 Amendment D, slice N2e-4: Nightfall's Projects board and Settings. A project's columns are faint tinted surfaces without a
// frame or a head hairline, a setting's select and plain button are soft chips, and a segmented control's chosen item sinks into the
// canvas tone with its accent ring kept (the contrast table's mark). Every rule is for a canvas window, and every line comes back as
// `--edge`, so a flat window (Classic, High contrast), more contrast and forced colours keep today's lines; the phone is N7's.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { readStyles } from './readStyles';

const css = readStyles();
const NIGHTFALL = ":root:not([data-layout='flat'])";
const rule = (selector: string) => {
  const at = css.indexOf(`${selector} {`);
  expect(at, selector).toBeGreaterThan(-1);
  const body = css.slice(at + selector.length + 2);
  return body.slice(0, body.indexOf('}'));
};
const PLAIN = ".kit-btn:not(.kit-btn--primary, .kit-btn--danger, .kit-btn--ghost, .kit-btn--danger-ghost)";

describe("Nightfall's Projects board", () => {
  it('draws a column in the main area as a faint tinted surface whose frame is the edge', () => {
    const lane = rule(`${NIGHTFALL} .shell-main [data-board-lanes] > section`);
    expect(lane).toContain('border-color: var(--edge);');
    // t-16326: each column in its own tone (`kit-tone-*` on the section).
    expect(lane).toContain('background: color-mix(in oklab, var(--kit-fg) 6%, transparent);');
    expect(lane).toContain('border-radius: var(--radius-l);');
    expect(rule(`${NIGHTFALL} .shell-main [data-board-lanes] > section > h3`)).toContain('border-bottom-color: var(--edge);');
  });

  it("leaves shell.css's flat columns, the phone's and the sidebar's boards as they are", () => {
    const shell = readFileSync('src/shell/shell.css', 'utf8');
    expect(shell).toContain('.shell-main [data-board-lanes] > section { padding-inline: 0; border-color: transparent; }');
    for (const line of css.split('\n').filter((l) => l.includes('[data-board-lanes] > section') && l.includes('{'))) {
      expect(line, line).toMatch(/^:root:not\(\[data-layout='flat'\]\) \.shell-main /);
    }
  });
});

describe("Nightfall's Settings controls", () => {
  it("draws a setting's select and plain button as soft chips, a theme's own line first", () => {
    expect(rule(`  ${NIGHTFALL} .set-card:not(.phone *) select`)).toBe(' border-color: var(--inputs-line, var(--edge)); background-color: var(--inputs-surface, var(--surface-2)); ');
    expect(rule(`  ${NIGHTFALL} .set-card:not(.phone *) ${PLAIN}`)).toContain('border-color: var(--buttons-line, var(--edge));');
  });

  it("sinks a segmented control's chosen item into the canvas tone and keeps its accent ring", () => {
    expect(rule(`  ${NIGHTFALL} :is(.kit-seg:not([data-sliding]) .kit-seg__item[aria-checked='true'], .kit-seg__ghost):not(.phone *, .kit-seg--chips *)`)).toBe(' background: var(--surface-0); ');
    // A filter chip has no track to sink into: its chosen one keeps a tint of its own, stronger than the others' (t-15766).
    expect(rule("  .kit-seg--chips .kit-seg__item[aria-checked='true']")).toContain('background: var(--chip-on);');
    // The ring is the chosen mark the contrast table holds at 3:1 (kitContrast.test.ts): Nightfall changes only the fill.
    expect(rule("  .kit-seg__item[aria-checked='true']")).toContain('box-shadow: inset 0 0 0 1px var(--text-muted);');
  });
});
