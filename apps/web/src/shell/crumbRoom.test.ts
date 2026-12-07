// The top bar's breadcrumb takes the room beside the search before it cuts anything (white/agent-85's finding on the t-3977 stack,
// agent-191): the search narrows first, down to 15rem, while it stays in the window's centre; then the item (the last part) is cut, then
// the project, which keeps a few letters; the place's word is never cut. jsdom has no layout, so the rules themselves are checked here;
// the widths were measured in Chromium at 1024/1200/1440 px, 100 % and 150 %.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const css = readFileSync('src/shell/shell.css', 'utf8');
const rule = (selector: string) => new RegExp(`\\n${selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')} \\{([^}]*)\\}`).exec(css)?.[1] ?? '';
const prop = (body: string, name: string) => new RegExp(`(?:^|[;\\n]|\\*/)\\s*${name}:\\s*([^;]+)`).exec(body)?.[1]?.trim();

describe('the breadcrumb\'s room in the top bar', () => {
  it('has no width cap of its own: its column bounds it, so it never cuts while room is free', () => {
    expect(prop(rule('.shell-crumb'), 'max-width')).toBeUndefined();
  });
  it('lets the search narrow first, to 15rem, between two equal sides', () => {
    const columns = prop(rule('.shell-top'), 'grid-template-columns') ?? '';
    expect(columns).toMatch(/^minmax\(0, 1fr\) clamp\(15rem, 100vw - \d+rem, 28rem\) minmax\(0, 1fr\)$/);
  });
  it('cuts the item before the project, keeps a few letters of the project and the whole place', () => {
    expect(prop(rule('.shell-crumb__place'), 'flex')).toBe('none');
    const part = rule('.shell-crumb__part');
    const here = rule('.shell-crumb__part--here');
    const shrink = (body: string) => Number(prop(body, 'flex-shrink') ?? prop(body, 'flex')?.split(/\s+/)[1]);
    expect(shrink(here)).toBeGreaterThanOrEqual(50 * shrink(part));
    expect(prop(part, 'min-width')).toBe('8ch');
  });
  // A floor holds room a short name does not fill (mac/agent-67: about 26 px after "proj" at 1200 px), so a name no longer than its
  // floor has none and is never cut. It comes after the item's rule, which it overrides.
  it('gives a short name no floor and never cuts it', () => {
    const short = rule('.shell-crumb__part--short');
    expect(prop(short, 'min-width')).toBe('0');
    expect(prop(short, 'flex')).toBe('none');
    expect(css.indexOf('\n.shell-crumb__part--short {')).toBeGreaterThan(css.indexOf('\n.shell-crumb__part--here {'));
  });
});
