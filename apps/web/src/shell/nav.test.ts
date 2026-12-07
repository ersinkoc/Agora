import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { shellWanted } from './nav';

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
  it('draws one edge beside the Agents place\'s list: the embedded old sidebar region drops its own', () => {
    const css = readFileSync('src/shell/shell.css', 'utf8');
    expect(css).toMatch(/\n\.shell-side \[data-region='sidebar'\] \{ border-width: 0; \}/);
    // The rule it outranks (two class/attribute parts against one), so a change there is seen here.
    expect(readFileSync('src/design/app.css', 'utf8')).toMatch(/\[data-region='sidebar'\] \{ border-inline-end-width:/);
  });
});
