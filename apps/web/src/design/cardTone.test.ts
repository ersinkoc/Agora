// One card tone (ADR-0024 Amendment B, the framed look): every kind of card the main area draws sits back in surface-0 there, unless a
// theme gives cards their own colour, and one token drives them all. Until 2026-12-18 two tones were drawn side by side: the card
// token is in `@theme inline`, so `bg-card` wrote its fallback (surface-1) where it was used and never saw the main area's override,
// which reached only the rules that read var(--color-card) by name (Needs you, Changes, Machines at surface-0; Home, Board, Usage's
// plans and Settings at surface-1).
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { readStyles } from './readStyles';

const bare = (css: string) => css.replace(/\/\*[\s\S]*?\*\//g, '');
const code = (f: string) => bare(readFileSync(f, 'utf8'));
const app = bare(readStyles());
const shell = code('src/shell/shell.css');
// The declarations of the first rule whose selector list is exactly `selector`.
const rule = (css: string, selector: string) => {
  const at = css.search(new RegExp(`(^|[\\s}])${selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\s*\\{`));
  expect(at, selector).toBeGreaterThanOrEqual(0);
  return css.slice(css.indexOf('{', at) + 1, css.indexOf('}', at));
};
const TOKEN = 'var(--cards-surface, var(--card-base, var(--surface-1)))';

describe('one card tone', () => {
  it('the card token reads the theme, then the place, then surface-1, and the main area sets the place to surface-0 in the same words', () => {
    expect(app).toContain(`--color-card: ${TOKEN};`);
    const main = rule(shell, '.shell-main');
    expect(main).toContain('--card-base: var(--surface-0);');
    expect(main).toContain(`--color-card: ${TOKEN};`);
    // Nightfall (ADR-0024 Amendment D, N2a): the canvas is surface-0, so its cards step up to surface-1; a flat window keeps the above.
    expect(rule(shell, ":root:not([data-layout='flat']) .shell-main")).toContain('--card-base: var(--surface-1);');
  });
  it('every card kind takes its surface from the card token', () => {
    for (const s of ['.tile', '.kit-card', '.set-card', '.kit-stat']) expect(rule(app, s), s).toMatch(/\bbg-card\b/);
    for (const s of ['.shell-machine', '.shell-main [data-changes-list] > li']) expect(rule(shell, s), s).toContain('background: var(--color-card)');
    expect(rule(code('src/shell/places/usage/usage.css'), '.shell-usage__card')).toContain('background: var(--color-card)');
    expect(readFileSync('src/components/Quota.tsx', 'utf8')).toMatch(/<article className={`[^`]*\bbg-card\b/);
  });
  it('the Needs you card is in the same tone but on the base tokens, whatever a theme says (ADR-0113 floor)', () => {
    const needs = rule(shell, '.needs-page__card');
    expect(needs).toContain('background: var(--surface-0)');
    expect(needs).not.toContain('--color-card');
  });
});
