import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { readStyles } from '../design/readStyles';

// xterm.js gives its own element the class `terminal`. A rule of ours on `.terminal` (padding, height, clipping) lands on that element
// too, pushes the screen out of xterm's box, and the lowest pixels of the bottom row stop reaching the program (they hit the host).
const sheets = { 'design/app.css': readStyles(), 'phone/phone.css': readFileSync(new URL('../phone/phone.css', import.meta.url), 'utf8') };
const bareTerminal = /\.terminal(?![\w-])/;

describe('the element the terminal is mounted in', () => {
  it('is styled through a class xterm.js does not use', () => {
    for (const [sheet, text] of Object.entries(sheets)) {
      const css = text.replace(/\/\*[\s\S]*?\*\//g, '');
      const hits = css.split('\n').filter((l) => bareTerminal.test(l));
      expect(hits, sheet).toEqual([]);
    }
    const view = readFileSync(new URL('./TerminalView.tsx', import.meta.url), 'utf8');
    expect(view).toContain('className="terminal-host" role="region"');
  });
});
