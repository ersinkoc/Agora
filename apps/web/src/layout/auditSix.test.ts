// Evidence audit "six scopes" (2026-12-01/02): the proofs of F511, F512, F513, F516, F517, F518, F519 and F521 kept as regression
// tests (each failed before its fix; the audit's runs are in its ledgers). F520 is in terminal/FindBar.test.tsx, F515 in the hub's
// board tests, F514 in the ACP adapter's, F510 in the terminal client's chat tests.
import { describe, expect, it } from 'vitest';
import { placeMenu } from './placement';
import { freshId, isValid, normaliseRatios, panesOf, parseLayout, serialiseLayout } from './tree';
import { TouchScroll, Wheel, type WheelState } from '../terminal/wheel';
import { readJsonc, readYaml } from '../themes/import/read';

describe('layout', () => {
  it('F511: a menu stays inside a viewport that does not start at the top', () => {
    const menu = { width: 200, height: 100 };
    const viewport = { left: 0, top: 100, right: 390, bottom: 400 };
    const trigger = (top: number, height = 28) => ({ left: 20, right: 100, top, bottom: top + height });
    for (const [anchor, side, top] of [
      [trigger(470), 'above', 292],
      [trigger(20), 'below', 108],
      [trigger(150), 'below', 182],
      [trigger(360, 100), 'above', 256],
    ] as const) {
      const p = placeMenu(anchor, menu, viewport);
      expect([p.side, p.top]).toEqual([side, top]);
      expect(p.top + Math.min(p.maxHeight, menu.height)).toBeLessThanOrEqual(392);
    }
    const tiny = placeMenu(trigger(470), menu, { ...viewport, bottom: 110 });
    expect([tiny.top, tiny.maxHeight]).toEqual([105, 0]);
  });

  it('F516: imported pane ids that are huge or repeated come out unique and within the id limit', () => {
    const parse = (ids: (string | undefined)[]) => {
      const result = parseLayout({ version: 1, root: { type: 'tabs', children: ids.map((id) => ({ type: 'pane', panel: 'empty', id })) } });
      if (!result.ok) throw new Error(result.error);
      expect(isValid(result.layout)).toBe(true);
      expect(parseLayout(JSON.parse(serialiseLayout(result.layout)))).toEqual(result);
      return panesOf(result.layout.root).map((p) => p.id);
    };
    expect(parse(['p9007199254740992', 'p9007199254740992'])).toEqual(['p9007199254740992', 'p9007199254740993']);
    expect(parse(['p7', 'p9', undefined])).toEqual(['p7', 'p9', 'p10']);
    const max = `p${'9'.repeat(63)}`;
    expect(parse([max, 'p1', max, undefined])).toEqual([max, 'p1', 'p2', 'p3']);
    expect(freshId({ type: 'pane', id: 'plain', panel: 'empty' }, new Set(['p40']))).toBe('p41');
  });

  it('F519: finite split weights keep their proportions when their sum overflows', () => {
    const parsed = (() => {
      expect(normaliseRatios([Number.MIN_VALUE, 1], 2)).toEqual([0.5, 0.5]);
      return parseLayout({ version: 1, root: { type: 'split', direction: 'row', ratios: [1e308, 1e308, 5e307],
        children: ['terminal', 'files', 'chat'].map((panel) => ({ type: 'pane', id: panel, panel })) } });
    })();
    expect(parsed.ok && parsed.layout.root.type === 'split' && isValid(parsed.layout)).toBe(true);
    if (parsed.ok && parsed.layout.root.type === 'split') expect(parsed.layout.root.ratios).toEqual([0.4, 0.4, 0.2]);
    expect(normaliseRatios([0.75, 0.25], 2)).toEqual([0.75, 0.25]);
    expect(normaliseRatios([2, 1], 2)).toEqual([2 / 3, 1 / 3]);
    expect(normaliseRatios([0, 3], 2)).toEqual([0.5, 0.5]);
    expect(normaliseRatios([Number.MIN_VALUE, 2], 2)).toEqual([0.5, 0.5]);
    expect(normaliseRatios([1e308, 1e308, Number.MIN_VALUE], 3)).toEqual([1 / 3, 1 / 3, 1 / 3]);
  });
});

describe('terminal input', () => {
  const alt: WheelState = { altScreen: true, mouse: false, rows: 24, cellHeight: 18 };

  it('F512: a wheel notch is a whole step whatever a trackpad left over', () => {
    const history = { ...alt, altScreen: false };
    const event = (deltaY: number, timeStamp: number) => ({ deltaY, timeStamp, deltaMode: 0, shiftKey: false, ctrlKey: false, altKey: false });
    const wheel = new Wheel();
    expect(wheel.decide(event(9, 1000), alt)).toEqual({ kind: 'ignore' });
    expect(wheel.decide(event(-100, 1500), alt)).toEqual({ kind: 'arrows', count: 3, up: true });
    expect(wheel.decide(event(-9, 2000), alt)).toEqual({ kind: 'ignore' });
    expect(wheel.decide(event(100, 2500), history)).toEqual({ kind: 'scroll', lines: 3 });
    expect(wheel.decide(event(9, 3000), alt)).toEqual({ kind: 'ignore' });
    expect(wheel.decide(event(9, 3016), alt)).toEqual({ kind: 'arrows', count: 1, up: false });
    expect(wheel.decide(event(-100, 3500), { ...alt, mouse: true })).toEqual({ kind: 'pass' });
  });

  it('F517: a drag ignored while the program had the mouse sends nothing once it lets go', () => {
    const mouse = { ...alt, mouse: true };
    const ignore = { kind: 'ignore' };
    const t = new TouchScroll();
    t.start(100);
    expect(t.move(91, alt)).toEqual(ignore);
    expect(t.move(82, mouse)).toEqual(ignore);
    expect(t.move(73, mouse)).toEqual(ignore);
    expect(t.move(64, { ...alt, altScreen: false })).toEqual(ignore);
    expect(t.move(55, { ...alt, altScreen: false })).toEqual({ kind: 'scroll', lines: 1 });
    t.end();
    expect(t.move(100, alt)).toEqual(ignore);
  });
});

describe('theme import', () => {
  it('F513: a line comment ends at any line ending, a lone CR included', () => {
    for (const newline of ['\r', '\n', '\r\n']) {
      const lines = ['{', '  // leading comment', '  "colors": { "terminal.background": "#202020" }, // theme colour', '}'];
      expect(readJsonc(lines.join(newline))).toEqual({ colors: { 'terminal.background': '#202020' } });
    }
    expect(readJsonc('{"url":"https://example.test/","a":[1, // number\r]} // end')).toEqual({ url: 'https://example.test/', a: [1] });
    expect(readJsonc('{ // missing field\r broken }')).toBeUndefined();
  });

  it('F521: an unclosed block comment is refused and a comment never joins two tokens', () => {
    expect(readJsonc('{"colors":{"terminal.background":"#303030"}} /* unfinished')).toBeUndefined();
    expect(readJsonc('{"int":1/**/2}')).toBeUndefined();
    expect(readJsonc('[tr/* note */ue]')).toBeUndefined();
    expect(readJsonc('{"ok":true, /* unfinished')).toBeUndefined();
    expect(readJsonc('{/* head */"literal":"/**/","ok":/* separator */true,/* tail */}')).toEqual({ literal: '/**/', ok: true });
    expect(readJsonc('[1, /* real block */] // EOF')).toEqual([1]);
    expect(readJsonc('[1, // CR\r]')).toEqual([1]);
  });

  it('F518: a YAML merge never replaces a colour the mapping sets itself', () => {
    const defaults = ['defaults: &base', '  background: "#101010"', '  foreground: "#eeeeee"'];
    const explicit = 'background: "#303030"';
    const merge = '<<: *base';
    for (const entries of [[explicit, merge], [merge, explicit], [merge]]) {
      const r = readYaml([...defaults, 'primary:', ...entries.map((s) => `  ${s}`)].join('\n'));
      expect(r.values.get('primary.background')).toBe(entries.includes(explicit) ? '#303030' : '#101010');
      expect(r.values.get('primary.foreground')).toBe('#eeeeee');
      expect(r.copied?.has('defaults.foreground')).toBe(true);
    }
    const alias = readYaml([...defaults, 'active: *base'].join('\n'));
    expect([alias.values.get('active.background'), alias.values.get('active.foreground')]).toEqual(['#101010', '#eeeeee']);
    const unknown = readYaml(['primary:', `  ${explicit}`, '  <<: *missing'].join('\n'));
    expect(unknown.values.get('primary.background')).toBe('#303030');
    expect(unknown.skipped).toEqual(['primary']);
  });
});
