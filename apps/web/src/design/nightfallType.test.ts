// ADR-0024 Amendment D decision 5, slice N2e-1: Nightfall's type. A page head is 34 px at 750 with its facts under it, a list's head
// 22 px at 700, a section head 15 px at 650. Each size is a step of the theme's base text, so a theme's text size still scales them, and
// every rule is for a canvas window: Classic and High contrast are drawn flat and keep today's 20 px heads and margins.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const shell = readFileSync('src/shell/shell.css', 'utf8').replace(/\r\n/g, '\n');
const block = (() => {
  const at = shell.indexOf("Nightfall's type and room");
  expect(at).toBeGreaterThan(-1);
  const rest = shell.slice(at);
  const end = rest.indexOf('\n\n');
  return end === -1 ? rest : rest.slice(0, end);
})();
const rules = block.split('\n').filter((l) => l.startsWith(':root'));

describe("Nightfall's type", () => {
  it('sizes the three heads from the base text at the weights decision 5 gives', () => {
    expect(block).toMatch(/\.needs-page__title\) \{\n {2}font-size: calc\(var\(--text-16\) \* 2\.125\); font-weight: 750; letter-spacing: -0\.03em;/);
    expect(block).toContain('.chat-mailbox__title h2) { font-size: calc(var(--text-16) * 1.375); font-weight: 700;');
    expect(block).toContain('.fleet-home-group__title) { font-size: calc(var(--text-16) * 0.9375); font-weight: 650;');
    // 16 × 2.125 = 34, 16 × 1.375 = 22, 16 × 0.9375 = 15: no size of its own outside the base text's scale.
    expect(block).not.toMatch(/font-size:\s*\d/);
  });

  it('puts a page head’s facts under its name', () => {
    expect(block).toContain(".shell-main-head:not(.shell-main-head--detail) > .shell-meta { grid-row: 2; }");
    expect(block).toContain(':is(.fleet-home-head, .needs-page__ask, .shell-usage__head) { flex-direction: column;');
  });

  it('leaves a flat window as it was', () => {
    expect(rules.length).toBeGreaterThan(5);
    for (const rule of rules) expect(rule, rule).toMatch(/^:root:not\(\[data-layout='flat'\]\) /);
  });

  it('changes only the main area and the list beside the bar, not the right sidebar or the phone', () => {
    // A page's facts, section heads and room: in the page's scroll or Home's Overview (the console with its head), so a Usage pane
    // beside an agent, or the Fleet panel in a pane, keeps its small head and its own margin.
    expect(block).toContain(":root:not([data-layout='flat']) .shell-main :is(.shell-scroll, .fleet-console:has([data-home-head])) { padding: var(--space-8); }");
    expect(block).toContain(".shell-main :is(.shell-scroll, .fleet-console:has([data-home-head])) :is(.kit-group:not(.machine-jobs__fold), .fleet-home-group__title)");
    expect(block).toContain(".shell-main :is(.shell-scroll, .fleet-console:has([data-home-head])) :is(.fleet-home-head, .needs-page__ask, .shell-usage__head)");
    for (const rule of rules) expect(rule, rule).toMatch(/^:root:not\(\[data-layout='flat'\]\) (\.shell-main |:is\(\.shell-side__head h2, \.shell-main )/);
    // The ended jobs' fold is a button drawn as a group head: it keeps its muted words and their hover.
    expect(block).toContain('.kit-group:not(.machine-jobs__fold)');
  });
});
