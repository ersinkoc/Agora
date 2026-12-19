import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { ownAddress, shellWanted, writeAddress } from './nav';

const kv = (v: string | null) => ({ getItem: () => v });

describe('the window shell is the default (t-3703 S5)', () => {
  it('is drawn unless this browser stores agora.shell=off', () => {
    expect(shellWanted(kv(null))).toBe(true);
    expect(shellWanted(kv('on'))).toBe(true);
    expect(shellWanted(kv('off'))).toBe(false);
    expect(shellWanted(undefined)).toBe(true);
  });
  it('is drawn when the storage cannot be read', () => {
    expect(shellWanted({ getItem: () => { throw new Error('blocked'); } })).toBe(true);
  });
  it('holds absolute parts with no positioned parent inside its clip, so a long list never scrolls the page', () => {
    const rule = /\n\.shell \{([^}]*)\}/.exec(readFileSync('src/shell/shell.css', 'utf8'))?.[1] ?? '';
    expect(rule).toMatch(/overflow: hidden/);
    expect(rule).toMatch(/position: relative/);
  });
  it('takes the icons-only form in a short window, so the bar rarely scrolls', () => {
    const css = readFileSync('src/shell/shell.css', 'utf8');
    const short = /@media \(max-height: 640px\) \{([\s\S]*?)\n\}/.exec(css)?.[1] ?? '';
    expect(short).toMatch(/--shell-bar-w: 52px/);
    expect(short).toMatch(/\.shell-place em \{ display: none; \}/);
  });
  it('fits the second area\'s head at every width: the title is cut first, and a labelled button goes icon-only under 280 px', () => {
    const css = readFileSync('src/shell/shell.css', 'utf8');
    expect(/\n\.shell-side \{ container: shell-side \/ inline-size; \}/.test(css)).toBe(true);
    const title = /\n\.shell-side__head h2 \{([^}]*)\}/.exec(css)?.[1] ?? '';
    expect(title).toMatch(/min-width: 0/);
    expect(title).toMatch(/text-overflow: ellipsis/);
    expect(css).toMatch(/\n\.shell-side__head > :not\(h2\) \{ flex: none; \}/);
    const narrow = /@container shell-side \(max-width: 279px\) \{([\s\S]*?)\n\}/.exec(css)?.[1] ?? '';
    expect(narrow).toMatch(/\.kit-btn \[data-label\]/);
  });
  it('never scrolls the icon bar sideways: a short window\'s vertical scrollbar narrows the places instead', () => {
    const css = readFileSync('src/shell/shell.css', 'utf8');
    const bar = /\n\.shell-bar \{([^}]*)\}/.exec(css)?.[1] ?? '';
    expect(bar).toMatch(/overflow-y: auto/);
    expect(bar).toMatch(/overflow-x: hidden/);
    const place = /\n\.shell-place \{([^}]*)\}/.exec(css)?.[1] ?? '';
    expect(place).toMatch(/max-width: 100%/);
    expect(place).toMatch(/min-width: 0/);
  });
  it('draws one edge beside the Agents place\'s list: the embedded old sidebar region drops its own', () => {
    const css = readFileSync('src/shell/shell.css', 'utf8');
    expect(css).toMatch(/\n\.shell-side \[data-region='sidebar'\] \{ border-width: 0; \}/);
    // The rule it outranks (two class/attribute parts against one), so a change there is seen here.
    expect(readFileSync('src/design/app.css', 'utf8')).toMatch(/\[data-region='sidebar'\] \{ border-inline-end-width:/);
  });
});

describe('the shell writes its address (ADR-0024 Amendment C, S2)', () => {
  // A stand-in address bar that logs how it was written.
  const tracked = (start: string) => {
    const log: string[] = [];
    let hash = start;
    const proxy = { get hash() { return hash; }, set hash(to: string) { log.push(`push ${to}`); hash = to; }, replace: (to: string) => { log.push(`replace ${to}`); hash = to; } };
    return { proxy, log };
  };
  it('pushes a move from one place to another, so Back returns', () => {
    const { proxy, log } = tracked('#/agents/a1');
    writeAddress('#/projects/p1', false, proxy);
    expect(log).toEqual(['push #/projects/p1']);
    expect(ownAddress('#/projects/p1')).toBe(true);
    expect(ownAddress('#/projects/p1')).toBe(false);
  });
  it('replaces the bare window address and when asked, and writes nothing over the demo page or the same address', () => {
    for (const from of ['', '#/']) {
      const { proxy, log } = tracked(from);
      writeAddress('#/home', false, proxy);
      expect(log, from).toEqual(['replace #/home']);
    }
    const asked = tracked('#/board');
    writeAddress('#/projects', true, asked.proxy);
    expect(asked.log).toEqual(['replace #/projects']);
    for (const [from, to] of [['#/demo', '#/agents'], ['#/chat', '#/chat'], ['', '#/']] as const) {
      const { proxy, log } = tracked(from);
      ownAddress('');
      writeAddress(to, false, proxy);
      expect(log, `${from} → ${to}`).toEqual([]);
      expect(ownAddress(to)).toBe(false);
    }
  });
  it('counts only the address it wrote as its own', () => {
    const { proxy } = tracked('#/agents');
    writeAddress('#/chat', false, proxy);
    expect(ownAddress('#/home')).toBe(false);
    expect(ownAddress('#/chat')).toBe(false);
  });
});
