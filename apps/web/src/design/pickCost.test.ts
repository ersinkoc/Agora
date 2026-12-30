import { readdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { describe, expect, it } from 'vitest';

// t-16363: picking an agent took 170 ms with 500 agents because the browser styled the whole page anew, two or three times a pick. Two
// things made it: a custom property written on the page's root at every composer that came or went, and two `:has()` rules. The browser
// half of this guard, which sees any write, is scripts/e2e-banner-clear.mjs.
const SRC = join(import.meta.dirname, '..');
const files = readdirSync(SRC, { recursive: true, encoding: 'utf8' }).map((f) => f.replaceAll('\\', '/'));
const read = (f: string) => readFileSync(join(SRC, f), 'utf8');

/** Who may write a style on the page's root, and when; a component that comes and goes with an agent may not. */
const ROOT_WRITERS: Record<string, string> = {
  'net/desktopShell.ts': 'once, as the desktop app opens',
  'shell/toastRoom.ts': 'the shell’s right column, which stays while agents are picked',
};

describe('what a pick may not cost', () => {
  it('nobody but the listed files writes a style on the page’s root', () => {
    const writers = files.filter((f) => /\.tsx?$/.test(f) && !/\.test\.tsx?$/.test(f) && !f.startsWith('gen/') && !f.startsWith('themes/'))
      .filter((f) => { const text = read(f); return /documentElement\.style\b/.test(text) || (/=\s*(?:\w+\.)*documentElement\s*;/.test(text) && /\.style\.(?:setProperty|cssText)/.test(text)); })
      .map((f) => relative('.', f).replaceAll('\\', '/')).sort();
    expect(writers).toEqual(Object.keys(ROOT_WRITERS).sort());
  });
  it('no rule asks the page’s root what it holds: any element that comes or goes then styles the whole page anew (t-17659)', () => {
    const css = files.filter((f) => f.endsWith('.css')).map(read).join('\n').replace(/\/\*[\s\S]*?\*\//g, '');
    expect(css.match(/(?:html|:root)(?:\[[^\]]*\]|[.:#][\w-]+(?:\([^()]*\))?)*:has\([^{]*/g)).toBeNull();
  });
  it('the list’s head and the phone’s subtitle ask nothing of their children with :has()', () => {
    const css = files.filter((f) => f.endsWith('.css')).map(read).join('\n').replace(/\/\*[\s\S]*?\*\//g, '');
    expect(css.match(/\.(?:agent-list-head|phone-subtitle):has\([^{]*/g)).toBeNull();
  });
});
