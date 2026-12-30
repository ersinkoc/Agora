import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { BUILT_IN, contrast, looksOf } from '../themes/tokens';
import { starterThemes } from '../themes/starter';

const tokens = readFileSync('src/design/tokens.css', 'utf8');
// Match the alpha actually shipped in the token, rather than a second hand-maintained palette.
const alpha = (name: string) => {
  const percent = new RegExp(`--${name}: color-mix\\(in srgb, .*? ([\\d.]+)%, transparent\\)`).exec(tokens)?.[1];
  expect(percent, name).toBeDefined();
  return Number(percent) / 100;
};
const over = (fg: string, a: number, bg: string) => '#' + [1, 3, 5].map((p) => Math.round(
  parseInt(fg.slice(p, p + 2), 16) * a + parseInt(bg.slice(p, p + 2), 16) * (1 - a),
).toString(16).padStart(2, '0')).join('');

describe('shared scrollbars', () => {
  it('leaves only intentionally hidden local bars outside the shared rule, including the Agents list', () => {
    const local: string[] = [];
    for (const name of readdirSync('src', { recursive: true }) as string[]) {
      if (!/\.(?:css|tsx?)$/.test(name) || /\.test\.|[/\\]gen[/\\]/.test(name)
        || name.replaceAll('\\', '/') === 'design/parts/scrollbars.css') continue;
      const source = readFileSync(`src/${name}`, 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
      for (const match of source.matchAll(/scrollbar-(width|color)\s*:\s*([^\s;\]}"']+)/g)) {
        if (match[1] !== 'width' || match[2] !== 'none') local.push(`${name}: ${match[0]}`);
      }
    }
    expect(local).toEqual([]);
  });
  it('keeps quiet resting thumbs visible and hover, drag and more-contrast thumbs clear in every shipped theme', () => {
    for (const theme of [...BUILT_IN, ...starterThemes()]) for (const [scheme, look] of Object.entries(looksOf(theme))) {
      if (!look) continue;
      for (const surface of ['surface-0', 'surface-1', 'surface-2'] as const) {
        const bg = look.tokens[surface];
        for (const [state, fg, strength, minimum] of [
          ['rest', look.tokens['text-muted'], alpha('scrollbar-thumb'), 1.8],
          ['more contrast', look.tokens['text-muted'], alpha('scrollbar-thumb-contrast'), 3],
          ['hover', look.tokens['text-muted'], 1, 3], ['drag', look.tokens.text, 1, 3],
        ] as const) expect(contrast(over(fg, strength, bg), bg), `${theme.id}/${scheme}/${surface}/${state}`).toBeGreaterThanOrEqual(minimum);
      }
      const bg = look.terminal.background ?? look.tokens['surface-0'];
      const fg = look.terminal.foreground ?? look.tokens.text;
      for (const [name, minimum] of [['scrollbar-terminal-thumb', 1.8], ['scrollbar-terminal-thumb-contrast', 3],
        ['scrollbar-terminal-thumb-hover', 3], ['scrollbar-terminal-thumb-active', 3]] as const) {
        expect(contrast(over(fg, alpha(name), bg), bg), `${theme.id}/${scheme}/terminal/${name}`).toBeGreaterThanOrEqual(minimum);
      }
    }
  });

  it('checks xterm’s private scrollbar selector and 14 px fit contract when the dependency changes', () => {
    const vendor = (path: string) => readFileSync(`node_modules/@xterm/xterm/src/${path}`, 'utf8');
    const viewport = vendor('browser/Viewport.ts');
    expect(viewport).toContain('.xterm .xterm-scrollable-element > .scrollbar > .slider');
    expect(viewport).toContain('element.appendChild(this._scrollableElement.getDomNode())');
    expect(vendor('vs/base/browser/ui/scrollbar/scrollableElement.ts')).toContain("this._domNode.className = 'xterm-scrollable-element '");
    const bar = vendor('vs/base/browser/ui/scrollbar/abstractScrollbar.ts');
    expect(bar).toContain("'visible scrollbar '");
    expect(bar).toContain("this.slider.setClassName('slider')");
    expect(vendor('browser/shared/Constants.ts')).toMatch(/DEFAULT_SCROLL_BAR_WIDTH = 14/);
    // The window's own fit keeps that place free, and reads the cell where xterm's renderers write it (terminal/fit.ts).
    expect(readFileSync('src/terminal/fit.ts', 'utf8')).toContain('const SCROLL_BAR_PX = 14;');
    expect(vendor('browser/renderer/dom/DomRenderer.ts')).toContain('this.dimensions.device.cell.width = this.dimensions.device.char.width');
    // The browser check mounts the actual renderer and verifies this hierarchy, hit width, columns and auto-hide at runtime too.
  });
});
